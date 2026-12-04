//! M5Stack CoreS3 SE hand-wired prototype.
//!
//! Kept so the firmware can still be run on the prototype while rev A boards
//! are being made. Built with `--features board-cores3`.
//!
//! Board quirks:
//! - AXP2101 PMIC gates the display and peripheral rails.
//! - AW9523 GPIO expander carries the touch interrupt.
//! - LCD (ILI9342C) and microSD share one SPI bus, and GPIO35 is both the SD
//!   card's MISO and the LCD's DC line (see [`dual_mode_pin`](super::dual_mode_pin)).
//! - The prototype's sensors hang off a TCA9548A I2C multiplexer. The rest of
//!   the firmware is multiplexer-free (rev A has none), so the mux is put into
//!   pass-through at boot: every channel is enabled at once, which is safe
//!   because no two devices share an address.

use core::cell::RefCell;

use axp2101_embedded::AsyncAxp2101;
use baro_core::async_i2c_bus::AsyncI2cDevice;
use baro_core::display_profile::DisplayProfile;
use baro_core::power::BatteryStatus;
use baro_core::ui::TouchPoint;
use critical_section::Mutex as CsMutex;
use embassy_sync::mutex::Mutex as AsyncMutex;
use embedded_hal_async::i2c::I2c as _;
use embedded_hal_bus::spi::CriticalSectionDevice;
use esp_hal::Async;
use esp_hal::delay::Delay;
use esp_hal::gpio::{Level, Output, OutputConfig};
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::peripherals::{
    GPIO3, GPIO4, GPIO11, GPIO12, GPIO15, GPIO35, GPIO36, GPIO37, I2C0, SPI2,
};
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_hal::time::Rate;
use ft6336u_driver::FT6336U;
use log::{error, info, warn};
use mipidsi::Builder as DisplayBuilder;
use mipidsi::interface::SpiInterface;
use mipidsi::models::ILI9342CRgb565;
use mipidsi::options::{ColorInversion, ColorOrder};
use static_cell::StaticCell;

use super::dual_mode_pin::{
    DualModePin, DualModePinAsOutput, InputModeSpiDevice, OutputModeSpiDevice,
};
use super::{
    Board, BoardError, DISPLAY_SPI_BUFFER_LEN, I2C_FREQUENCY_KHZ, I2cBus, SPI_FREQUENCY_MHZ,
    SharedI2c, SpiBusDevice, probe_sd_card,
};
use crate::touch::TouchInput;

/// 320x240 ILI9342C built into the CoreS3.
pub const DISPLAY_PROFILE: DisplayProfile = DisplayProfile::CORES3;

/// GPIO shared between the SD card's MISO and the LCD's DC line.
const DUAL_MODE_GPIO: u8 = 35;

/// I2C address of the AW9523 GPIO expander.
const GPIO_EXPANDER_ADDRESS: u8 = 0x58;

/// AW9523 pin (P1_2) wired to the touch controller's interrupt.
const TOUCH_INTERRUPT_EXPANDER_PIN: u8 = 10;

/// Rail voltage for the display (ALDO4).
const DISPLAY_RAIL_MILLIVOLTS: u16 = 3300;

/// I2C address of the prototype's TCA9548A multiplexer.
const SENSOR_MUX_ADDRESS: u8 = 0x70;

/// TCA9548A control byte enabling all eight downstream channels.
const SENSOR_MUX_ALL_CHANNELS: u8 = 0xFF;

static DUAL_MODE_PIN: DualModePin<DUAL_MODE_GPIO> = DualModePin::new();

/// Display driver type.
pub type Display = mipidsi::Display<
    SpiInterface<
        'static,
        OutputModeSpiDevice<SpiBusDevice, DUAL_MODE_GPIO>,
        DualModePinAsOutput<DUAL_MODE_GPIO>,
    >,
    ILI9342CRgb565,
    Output<'static>,
>;

/// SPI device the SD card is driven through.
pub type SdCardSpi = InputModeSpiDevice<SpiBusDevice, DUAL_MODE_GPIO>;

/// Touch controller type.
pub type Touch = Ft6336uTouch;

/// The prototype has no battery measurement wired up.
pub enum BatteryGauge {}

impl BatteryGauge {
    /// Never called: no value of this type exists.
    pub async fn read(&mut self) -> Option<BatteryStatus> {
        match *self {}
    }
}

/// Peripherals this board claims.
pub struct Resources {
    pub i2c0: I2C0<'static>,
    pub i2c_sda: GPIO12<'static>,
    pub i2c_scl: GPIO11<'static>,
    pub spi2: SPI2<'static>,
    pub spi_sck: GPIO36<'static>,
    pub spi_mosi: GPIO37<'static>,
    pub spi_miso: GPIO35<'static>,
    pub lcd_cs: GPIO3<'static>,
    pub lcd_rst: GPIO15<'static>,
    pub sd_cs: GPIO4<'static>,
}

/// Move this board's peripherals out of an `esp_hal::peripherals::Peripherals`.
#[macro_export]
macro_rules! board_resources {
    ($peripherals:ident) => {
        $crate::board::Resources {
            i2c0: $peripherals.I2C0,
            i2c_sda: $peripherals.GPIO12,
            i2c_scl: $peripherals.GPIO11,
            spi2: $peripherals.SPI2,
            spi_sck: $peripherals.GPIO36,
            spi_mosi: $peripherals.GPIO37,
            spi_miso: $peripherals.GPIO35,
            lcd_cs: $peripherals.GPIO3,
            lcd_rst: $peripherals.GPIO15,
            sd_cs: $peripherals.GPIO4,
        }
    };
}

/// FT6336U capacitive touch controller built into the CoreS3.
pub struct Ft6336uTouch {
    inner: FT6336U<SharedI2c>,
}

impl TouchInput for Ft6336uTouch {
    type Error = ft6336u_driver::Error<esp_hal::i2c::master::Error>;

    async fn poll(&mut self) -> Result<Option<TouchPoint>, Self::Error> {
        let data = self.inner.scan().await?;
        if data.touch_count == 0 {
            return Ok(None);
        }
        let point = &data.points[0];
        Ok(Some(TouchPoint {
            x: point.x,
            y: point.y,
        }))
    }
}

/// Bring up power, the buses, display, SD card and touch controller.
pub async fn init(resources: Resources) -> Result<Board, BoardError> {
    info!("Configuring I2C devices...");
    let i2c = I2c::new(
        resources.i2c0,
        I2cConfig::default().with_frequency(Rate::from_khz(I2C_FREQUENCY_KHZ)),
    )
    .map_err(|_| BoardError::I2cBus)?
    .with_sda(resources.i2c_sda)
    .with_scl(resources.i2c_scl)
    .into_async();

    static I2C_BUS: StaticCell<I2cBus> = StaticCell::new();
    let i2c_bus: &'static I2cBus = I2C_BUS.init(AsyncMutex::new(i2c));

    // The display rail comes from the PMIC, so power is first.
    init_power(i2c_bus).await;
    init_gpio_expander(i2c_bus).await;
    let touch = init_touch(i2c_bus).await;
    open_sensor_mux(i2c_bus).await;

    info!("Configuring SPI devices...");
    let spi = Spi::new(
        resources.spi2,
        SpiConfig::default()
            .with_frequency(Rate::from_mhz(SPI_FREQUENCY_MHZ))
            .with_mode(esp_hal::spi::Mode::_0),
    )
    .map_err(|_| BoardError::SpiBus)?
    .with_sck(resources.spi_sck)
    .with_mosi(resources.spi_mosi)
    .with_miso(resources.spi_miso)
    .into_async();

    static SPI_BUS: StaticCell<CsMutex<RefCell<Spi<'static, Async>>>> = StaticCell::new();
    let spi_bus = SPI_BUS.init(CsMutex::new(RefCell::new(spi)));

    let lcd_cs = Output::new(resources.lcd_cs, Level::High, OutputConfig::default());
    let sd_cs = Output::new(resources.sd_cs, Level::High, OutputConfig::default());
    let display_spi = CriticalSectionDevice::new(spi_bus, lcd_cs, Delay::new())
        .map_err(|_| BoardError::SpiDevice { device: "display" })?;
    let sd_spi = CriticalSectionDevice::new(spi_bus, sd_cs, Delay::new())
        .map_err(|_| BoardError::SpiDevice { device: "SD card" })?;

    // GPIO35 is flipped to output for the display and back to input for the card.
    let display_spi = OutputModeSpiDevice::new(display_spi, &DUAL_MODE_PIN);
    let sd_spi = InputModeSpiDevice::new(sd_spi, &DUAL_MODE_PIN);

    static DISPLAY_SPI_BUFFER: StaticCell<[u8; DISPLAY_SPI_BUFFER_LEN]> = StaticCell::new();
    let display_buffer = DISPLAY_SPI_BUFFER.init([0u8; DISPLAY_SPI_BUFFER_LEN]);
    let lcd_dc = DualModePinAsOutput::new(&DUAL_MODE_PIN);
    let lcd_rst = Output::new(resources.lcd_rst, Level::High, OutputConfig::default());

    let display = DisplayBuilder::new(
        ILI9342CRgb565,
        SpiInterface::new(display_spi, lcd_dc, display_buffer),
    )
    .reset_pin(lcd_rst)
    .display_size(DISPLAY_PROFILE.width_px(), DISPLAY_PROFILE.height_px())
    .color_order(ColorOrder::Bgr)
    .invert_colors(ColorInversion::Inverted)
    .init(&mut embassy_time::Delay)
    .map_err(|_| BoardError::DisplayInit)?;
    info!("Display ready");

    info!("Configuring SD card...");
    let sd_card = embedded_sdmmc::SdCard::new(sd_spi, Delay::new());
    let sd_card_size_bytes = probe_sd_card(&sd_card);

    Ok(Board {
        display,
        sd_card,
        sd_card_size_bytes,
        touch,
        i2c_bus,
        battery: None,
    })
}

/// Enable the PMIC rails. Failures are logged and boot continues, since a
/// partially powered board may still be usable.
async fn init_power(i2c_bus: &'static I2cBus) {
    info!("Configuring power management");
    let mut pmic = AsyncAxp2101::new(AsyncI2cDevice::new(i2c_bus));

    match pmic.init().await {
        Ok(_) => info!("Power management ready"),
        Err(e) => error!("Power init failed: {:?}", e),
    }
    if let Err(e) = pmic
        .set_charging_led_mode(axp2101_embedded::ChargeLedMode::On)
        .await
    {
        warn!("Failed to set charging LED mode: {:?}", e);
    }
    if let Err(e) = pmic.enable_aldo1().await {
        error!("Failed to enable ALDO1: {:?}", e);
    }
    if let Err(e) = pmic.enable_aldo2().await {
        error!("Failed to enable ALDO2: {:?}", e);
    }
    if let Err(e) = pmic.enable_aldo3().await {
        error!("Failed to enable ALDO3: {:?}", e);
    }
    if let Err(e) = pmic.enable_aldo4().await {
        error!("Failed to enable ALDO4: {:?}", e);
    }
    if let Err(e) = pmic.enable_bldo1().await {
        error!("Failed to enable BLDO1: {:?}", e);
    }
    if let Err(e) = pmic.enable_bldo2().await {
        error!("Failed to enable BLDO2: {:?}", e);
    }
    if let Err(e) = pmic.enable_dldo1().await {
        error!("Failed to enable DLDO1: {:?}", e);
    }
    if let Err(e) = pmic.set_aldo4_voltage(DISPLAY_RAIL_MILLIVOLTS).await {
        error!("Failed to set the display rail voltage: {:?}", e);
    }
}

/// Route the touch interrupt through the GPIO expander.
async fn init_gpio_expander(i2c_bus: &'static I2cBus) {
    info!("Configuring GPIO expander...");
    let mut expander = aw9523_embedded::r#async::Aw9523Async::new(
        AsyncI2cDevice::new(i2c_bus),
        GPIO_EXPANDER_ADDRESS,
    );
    if let Err(e) = expander.init().await {
        warn!("GPIO expander init failed: {:?}", e);
    }
    if let Err(e) = expander
        .pin_mode(
            TOUCH_INTERRUPT_EXPANDER_PIN,
            aw9523_embedded::PinMode::Input,
        )
        .await
    {
        warn!("GPIO expander pin_mode config failed: {:?}", e);
    }
    if let Err(e) = expander
        .enable_interrupt(TOUCH_INTERRUPT_EXPANDER_PIN, true)
        .await
    {
        warn!("GPIO expander enable_interrupt failed: {:?}", e);
    }
}

async fn init_touch(i2c_bus: &'static I2cBus) -> Ft6336uTouch {
    info!("Configuring touch controller...");
    let mut touch = FT6336U::new(AsyncI2cDevice::new(i2c_bus));

    // Polling mode keeps INT low while touched, which suits continuous scans.
    if let Err(e) = touch
        .write_g_mode(ft6336u_driver::GestureMode::Polling)
        .await
    {
        warn!("Touch controller write_g_mode failed: {:?}", e);
    }
    match touch.read_chip_id().await {
        Ok(chip_id) => info!("Touch controller ready (chip: 0x{:02X})", chip_id),
        Err(e) => warn!("Touch controller did not answer: {:?}", e),
    }
    Ft6336uTouch { inner: touch }
}

/// Put the sensor multiplexer into pass-through so every sensor is reachable
/// at its own address, exactly as on the multiplexer-free rev A board.
async fn open_sensor_mux(i2c_bus: &'static I2cBus) {
    let mut i2c = AsyncI2cDevice::new(i2c_bus);
    match i2c
        .write(SENSOR_MUX_ADDRESS, &[SENSOR_MUX_ALL_CHANNELS])
        .await
    {
        Ok(()) => info!("Sensor multiplexer set to pass-through"),
        Err(e) => warn!("Sensor multiplexer did not answer: {:?}", e),
    }
}
