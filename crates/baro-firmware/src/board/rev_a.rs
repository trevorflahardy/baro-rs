//! Rev A main board (`hardware/`): ESP32-S3-WROOM-1-N16R8.
//!
//! The GPIO assignment mirrors `hardware/src/pins.ts`, which is the source of
//! truth; change both together.
//!
//! | Signal    | GPIO | Notes                                   |
//! |-----------|------|-----------------------------------------|
//! | TOUCH_RST | 1    | CST816S reset (J6)                      |
//! | TOUCH_INT | 2    | CST816S interrupt (J6), not used yet    |
//! | BAT_SENSE | 4    | ADC1 channel 3, 100k/100k divider       |
//! | I2C_SDA   | 8    | sensors, RTC and touch share one bus    |
//! | I2C_SCL   | 9    |                                         |
//! | LCD_CS    | 10   | GC9A01 (J4)                             |
//! | SPI_MOSI  | 11   | display + microSD                       |
//! | SPI_SCK   | 12   |                                         |
//! | SPI_MISO  | 13   | microSD only                            |
//! | SD_CS     | 14   |                                         |
//! | LCD_DC    | 15   |                                         |
//! | LCD_RST   | 16   |                                         |
//! | LCD_BL    | 17   | backlight enable, active high           |
//!
//! Every I2C device has a distinct address (SHT40 0x44, SCD41 0x62, BH1750
//! 0x23, BMP388 0x76, DS3231 0x68, CST816S 0x15), so there is no multiplexer.

use core::cell::RefCell;

use baro_core::async_i2c_bus::AsyncI2cDevice;
use baro_core::display_profile::DisplayProfile;
use baro_core::power::BatteryStatus;
use critical_section::Mutex as CsMutex;
use embassy_sync::mutex::Mutex as AsyncMutex;
use embedded_hal_bus::spi::CriticalSectionDevice;
use esp_hal::Async;
use esp_hal::analog::adc::{Adc, AdcCalCurve, AdcConfig, AdcPin, Attenuation};
use esp_hal::delay::Delay;
use esp_hal::gpio::{Input, InputConfig, Level, Output, OutputConfig};
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::peripherals::{
    ADC1, GPIO1, GPIO2, GPIO4, GPIO8, GPIO9, GPIO10, GPIO11, GPIO12, GPIO13, GPIO14, GPIO15,
    GPIO16, GPIO17, I2C0, SPI2,
};
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_hal::time::Rate;
use log::{info, warn};
use mipidsi::Builder as DisplayBuilder;
use mipidsi::interface::SpiInterface;
use mipidsi::models::GC9A01;
use mipidsi::options::{ColorInversion, ColorOrder};
use static_cell::StaticCell;

use super::{
    Board, BoardError, DISPLAY_SPI_BUFFER_LEN, I2C_FREQUENCY_KHZ, I2cBus, SPI_FREQUENCY_MHZ,
    SharedI2c, SpiBusDevice, probe_sd_card,
};
use crate::drivers::cst816s::Cst816s;

/// 1.28" 240x240 round GC9A01 on header J4.
pub const DISPLAY_PROFILE: DisplayProfile = DisplayProfile::ROUND_240;

/// Battery sense divider: R6 from VBAT to the pin, R7 from the pin to ground.
const BATTERY_DIVIDER_TOP_OHMS: u32 = 100_000;
const BATTERY_DIVIDER_BOTTOM_OHMS: u32 = 100_000;

/// Samples averaged per battery reading to smooth ADC noise.
const BATTERY_SAMPLE_COUNT: u32 = 16;

/// Display driver type.
pub type Display =
    mipidsi::Display<SpiInterface<'static, SpiBusDevice, Output<'static>>, GC9A01, Output<'static>>;

/// SPI device the SD card is driven through.
pub type SdCardSpi = SpiBusDevice;

/// Touch controller type.
pub type Touch = Cst816s<SharedI2c, Output<'static>>;

/// Peripherals this board claims.
pub struct Resources {
    pub i2c0: I2C0<'static>,
    pub i2c_sda: GPIO8<'static>,
    pub i2c_scl: GPIO9<'static>,
    pub spi2: SPI2<'static>,
    pub spi_sck: GPIO12<'static>,
    pub spi_mosi: GPIO11<'static>,
    pub spi_miso: GPIO13<'static>,
    pub lcd_cs: GPIO10<'static>,
    pub lcd_dc: GPIO15<'static>,
    pub lcd_rst: GPIO16<'static>,
    pub lcd_backlight: GPIO17<'static>,
    pub sd_cs: GPIO14<'static>,
    pub touch_int: GPIO2<'static>,
    pub touch_rst: GPIO1<'static>,
    pub adc1: ADC1<'static>,
    pub battery_sense: GPIO4<'static>,
}

/// Move this board's peripherals out of an `esp_hal::peripherals::Peripherals`.
#[macro_export]
macro_rules! board_resources {
    ($peripherals:ident) => {
        $crate::board::Resources {
            i2c0: $peripherals.I2C0,
            i2c_sda: $peripherals.GPIO8,
            i2c_scl: $peripherals.GPIO9,
            spi2: $peripherals.SPI2,
            spi_sck: $peripherals.GPIO12,
            spi_mosi: $peripherals.GPIO11,
            spi_miso: $peripherals.GPIO13,
            lcd_cs: $peripherals.GPIO10,
            lcd_dc: $peripherals.GPIO15,
            lcd_rst: $peripherals.GPIO16,
            lcd_backlight: $peripherals.GPIO17,
            sd_cs: $peripherals.GPIO14,
            touch_int: $peripherals.GPIO2,
            touch_rst: $peripherals.GPIO1,
            adc1: $peripherals.ADC1,
            battery_sense: $peripherals.GPIO4,
        }
    };
}

/// Battery voltage measurement through the BAT_SENSE divider.
pub struct BatteryGauge {
    adc: Adc<'static, ADC1<'static>, esp_hal::Blocking>,
    pin: AdcPin<GPIO4<'static>, ADC1<'static>, AdcCalCurve<ADC1<'static>>>,
}

impl BatteryGauge {
    fn new(adc1: ADC1<'static>, sense: GPIO4<'static>) -> Self {
        let mut config = AdcConfig::new();
        // 11 dB covers the divider's full range (half of a 4.2 V cell).
        let pin =
            config.enable_pin_with_cal::<_, AdcCalCurve<ADC1<'static>>>(sense, Attenuation::_11dB);
        Self {
            adc: Adc::new(adc1, config),
            pin,
        }
    }

    /// Measure the cell; `None` when no battery is connected.
    pub async fn read(&mut self) -> Option<BatteryStatus> {
        let mut total_millivolts: u32 = 0;
        for _ in 0..BATTERY_SAMPLE_COUNT {
            // The curve calibration scheme reports millivolts at the pin.
            total_millivolts += u32::from(self.adc.read_blocking(&mut self.pin));
        }
        let sense_millivolts = total_millivolts / BATTERY_SAMPLE_COUNT;
        BatteryStatus::from_divider_millivolts(
            u16::try_from(sense_millivolts).unwrap_or(u16::MAX),
            BATTERY_DIVIDER_TOP_OHMS,
            BATTERY_DIVIDER_BOTTOM_OHMS,
        )
    }
}

/// Bring up the buses, display, SD card, touch controller and battery gauge.
pub async fn init(resources: Resources) -> Result<Board, BoardError> {
    let i2c_bus = init_i2c_bus(resources.i2c0, resources.i2c_sda, resources.i2c_scl)?;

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

    static DISPLAY_SPI_BUFFER: StaticCell<[u8; DISPLAY_SPI_BUFFER_LEN]> = StaticCell::new();
    let display_buffer = DISPLAY_SPI_BUFFER.init([0u8; DISPLAY_SPI_BUFFER_LEN]);
    let lcd_dc = Output::new(resources.lcd_dc, Level::Low, OutputConfig::default());
    let lcd_rst = Output::new(resources.lcd_rst, Level::High, OutputConfig::default());

    let display = DisplayBuilder::new(
        GC9A01,
        SpiInterface::new(display_spi, lcd_dc, display_buffer),
    )
    .reset_pin(lcd_rst)
    .display_size(DISPLAY_PROFILE.width_px(), DISPLAY_PROFILE.height_px())
    .color_order(ColorOrder::Bgr)
    .invert_colors(ColorInversion::Inverted)
    .init(&mut embassy_time::Delay)
    .map_err(|_| BoardError::DisplayInit)?;

    // Light the panel only once it holds a defined image. The pin is leaked
    // on purpose: dropping it would return the GPIO to its reset state.
    static BACKLIGHT: StaticCell<Output<'static>> = StaticCell::new();
    BACKLIGHT.init(Output::new(
        resources.lcd_backlight,
        Level::High,
        OutputConfig::default(),
    ));
    info!("Display ready");

    info!("Configuring SD card...");
    let sd_card = embedded_sdmmc::SdCard::new(sd_spi, Delay::new());
    let sd_card_size_bytes = probe_sd_card(&sd_card);

    // TOUCH_INT is claimed and pulled up so the line never floats; touch is
    // polled over I2C rather than interrupt driven.
    static TOUCH_INT: StaticCell<Input<'static>> = StaticCell::new();
    TOUCH_INT.init(Input::new(
        resources.touch_int,
        InputConfig::default().with_pull(esp_hal::gpio::Pull::Up),
    ));
    let touch_rst = Output::new(resources.touch_rst, Level::High, OutputConfig::default());
    let mut touch = Cst816s::new(AsyncI2cDevice::new(i2c_bus), touch_rst);
    match touch.init().await {
        Some(chip_id) => info!("Touch controller ready (chip: 0x{:02X})", chip_id),
        None => warn!("No touch controller answered; running without touch"),
    }

    Ok(Board {
        display,
        sd_card,
        sd_card_size_bytes,
        touch,
        i2c_bus,
        battery: Some(BatteryGauge::new(resources.adc1, resources.battery_sense)),
    })
}

fn init_i2c_bus(
    i2c0: I2C0<'static>,
    sda: GPIO8<'static>,
    scl: GPIO9<'static>,
) -> Result<&'static I2cBus, BoardError> {
    info!("Configuring I2C bus...");
    let i2c = I2c::new(
        i2c0,
        I2cConfig::default().with_frequency(Rate::from_khz(I2C_FREQUENCY_KHZ)),
    )
    .map_err(|_| BoardError::I2cBus)?
    .with_sda(sda)
    .with_scl(scl)
    .into_async();

    static I2C_BUS: StaticCell<I2cBus> = StaticCell::new();
    Ok(I2C_BUS.init(AsyncMutex::new(i2c)))
}
