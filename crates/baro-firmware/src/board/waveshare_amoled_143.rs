//! Waveshare ESP32-S3-Touch-AMOLED-1.43: ESP32-S3R8 (8 MB octal PSRAM) with
//! 16 MB flash and a 1.43" 466x466 round AMOLED.
//!
//! Pin map from Waveshare's documentation and schematic V1.2:
//!
//! | Signal       | GPIO   | Notes                                          |
//! |--------------|--------|------------------------------------------------|
//! | PANEL_TP_RST | 1      | reserved for the main board; header J1 here    |
//! | PANEL_VCI_EN | 2      | reserved for the main board; header J1 here    |
//! | BAT_ADC      | 4      | ADC1 channel 3, 200k/100k divider (R12/R17)    |
//! | SPK_SD       | 6      | MAX98357A SD_MODE (header), low = shut down    |
//! | TP_INT       | 7      | FT3168 interrupt (R38), not used: touch polled |
//! | IMU_INT      | 8      | QMI8658 INT1, not used: IMU polled             |
//! | QSPI_CS      | 9      | AMOLED, driven as a GPIO (see below)           |
//! | QSPI_CLK     | 10     |                                                |
//! | QSPI_D0..D3  | 11..14 |                                                |
//! | RTC_INT      | 15     | PCF85063, not used: time comes from the DS3231 |
//! | I2S_BCLK     | 16     | MAX98357A BCLK (header)                        |
//! | I2S_LRCLK    | 17     | MAX98357A LRC (header)                         |
//! | I2S_DOUT     | 18     | MAX98357A DIN (header)                         |
//! | AMOLED_RST   | 21     | also resets the FT3168 (R36)                   |
//! | SD_CS        | 38     | microSD on its own SPI bus                     |
//! | SD_MOSI      | 39     |                                                |
//! | SD_MISO      | 40     |                                                |
//! | SD_SCLK      | 41     |                                                |
//! | LCD_TE       | 42     | panel tearing-effect output, not used          |
//! | I2C_SDA      | 47     | touch, IMU, RTC and the external sensors       |
//! | I2C_SCL      | 48     |                                                |
//!
//! Waveshare's pin table names GPIO42 `AMOLED_EN`; schematic V1.2 routes it
//! to the panel's TE output and ties the panel's OL_EN to 3V3 (R34). It is
//! therefore claimed as an input and never driven.
//!
//! GPIO1 and GPIO2 are reserved for the main board's bare panel
//! (`RESERVED_GPIO` in `hardware/src/pins.ts`), which has a touch reset and a
//! supply enable of its own. On this board they only reach header J1. They
//! are claimed so nothing else takes them, pulled down so the open header
//! pins do not float, and never driven.
//!
//! Every I2C device has its own address (FT3168 0x38, QMI8658 0x6B,
//! PCF85063 0x51, plus SHT40 0x44, SCD41 0x62, BH1750 0x23, BMP388 0x76,
//! DS3231 0x68), so they all share the one bus.
//!
//! The panel's chip-select is a plain GPIO rather than the SPI peripheral's
//! hardware CS: a full-frame pixel write spans many DMA transfers and CS must
//! stay low across all of them.
//!
//! The voice amplifier is an external MAX98357A breakout on the GPIO header,
//! driven by I2S0 on its own DMA channel. Its SD pin is claimed first and
//! held low; until then the chip's internal 100k pull-down on SD keeps it
//! shut down.

use baro_core::async_i2c_bus::AsyncI2cDevice;
use baro_core::display_profile::DisplayProfile;
use baro_core::i2c_scan::KnownDevice;
use embassy_sync::mutex::Mutex as AsyncMutex;
use embedded_hal_bus::spi::ExclusiveDevice;
use esp_hal::Blocking;
use esp_hal::delay::Delay;
use esp_hal::gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull};
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::i2s::master::I2s;
use esp_hal::peripherals::{
    ADC1, DMA_CH0, DMA_CH1, GPIO1, GPIO2, GPIO4, GPIO6, GPIO7, GPIO8, GPIO9, GPIO10, GPIO11,
    GPIO12, GPIO13, GPIO14, GPIO15, GPIO16, GPIO17, GPIO18, GPIO21, GPIO38, GPIO39, GPIO40, GPIO41,
    GPIO42, GPIO47, GPIO48, I2C0, I2S0, SPI2, SPI3,
};
use esp_hal::spi::Mode as SpiMode;
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_hal::time::Rate;
use esp_hal::{dma_rx_buffer, dma_tx_buffer, dma_tx_stream_buffer};
use log::{info, warn};
use static_cell::StaticCell;

use super::battery::{BatteryGauge, SenseDivider};
use super::{Board, BoardError, I2C_FREQUENCY_KHZ, I2cBus, SharedI2c, probe_sd_card};
use crate::drivers::ft3168::{self, Ft3168};
use crate::drivers::max98357a::{self, Max98357a, STREAM_BUFFER_BYTES, STREAM_CHUNK_BYTES};
use crate::drivers::qmi8658::{self, Qmi8658};
use crate::drivers::qspi_amoled::{
    ControllerChoice, PanelController, QspiAmoled, hardware_reset, identify_controller,
};

/// 1.43" 466x466 round AMOLED.
pub const DISPLAY_PROFILE: DisplayProfile = DisplayProfile::ROUND_466;

/// How the AMOLED controller is chosen. Waveshare's examples read ID1 and
/// fall back to the CO5300 for anything that is not an SH8601; set
/// `Fixed(..)` if a lot's ID read turns out unreliable.
const AMOLED_CONTROLLER: ControllerChoice = ControllerChoice::Detect;

/// QSPI write clock (`pclk_hz` in Waveshare's `SH8601_PANEL_IO_QSPI_CONFIG`).
const AMOLED_QSPI_FREQUENCY_MHZ: u32 = 40;

/// Clock for the one-byte ID read. Waveshare bit-bangs this read with
/// microsecond delays, so it is done slowly here as well.
const AMOLED_ID_READ_FREQUENCY_KHZ: u32 = 1_000;

/// Panel brightness after init (Waveshare's sequences end at full, 0xFF).
const AMOLED_BRIGHTNESS: u8 = u8::MAX;

/// Pixel bytes per DMA transfer. There are two such buffers in internal
/// RAM (one on the wire, one being filled), so kept modest: a full 466x466
/// frame takes 54 transfers.
const AMOLED_PIXEL_BUFFER_BYTES: usize = 8_192;

/// DMA TX buffer for register writes, which carry a few parameter bytes.
const AMOLED_REGISTER_TX_BYTES: usize = 32;

/// DMA RX buffer; the panel is never read through DMA, but the driver needs one.
const AMOLED_DMA_RX_BYTES: usize = 32;

/// microSD SPI clock.
const SD_SPI_FREQUENCY_MHZ: u32 = 40;

/// Battery sense divider: R12 (200k) from VBAT to the pin, R17 (100k) to
/// ground (schematic V1.2; Waveshare's ADC example scales by 3 to match).
const BATTERY_DIVIDER: SenseDivider = SenseDivider {
    top: 200_000,
    bottom: 100_000,
};

/// PCF85063 RTC on the board (fixed address); unused, time comes from the DS3231.
const PCF85063_I2C_ADDRESS: u8 = 0x51;

/// Parts on the board itself that share the I2C bus with the external
/// sensors; the boot-time bus scan expects every one of them.
pub const I2C_DEVICES: &[KnownDevice] = &[
    KnownDevice::new("FT3168", &[ft3168::I2C_ADDRESS], true),
    KnownDevice::new("QMI8658", &qmi8658::I2C_ADDRESSES, true),
    KnownDevice::new("PCF85063", &[PCF85063_I2C_ADDRESS], true),
];

/// Display driver type.
pub type Display = QspiAmoled;

/// SPI device the SD card is driven through; the card has the bus to itself.
pub type SdCardSpi = ExclusiveDevice<Spi<'static, Blocking>, Output<'static>, Delay>;

/// Touch controller type.
pub type Touch = Ft3168<SharedI2c>;

/// Motion sensor type; `read` gives a `MotionReading`.
pub type Imu = Qmi8658<SharedI2c>;

/// Peripherals this board claims.
pub struct Resources {
    pub i2c0: I2C0<'static>,
    pub i2c_sda: GPIO47<'static>,
    pub i2c_scl: GPIO48<'static>,
    pub qspi: SPI2<'static>,
    pub qspi_dma: DMA_CH0<'static>,
    pub qspi_cs: GPIO9<'static>,
    pub qspi_clk: GPIO10<'static>,
    pub qspi_d0: GPIO11<'static>,
    pub qspi_d1: GPIO12<'static>,
    pub qspi_d2: GPIO13<'static>,
    pub qspi_d3: GPIO14<'static>,
    pub amoled_rst: GPIO21<'static>,
    pub amoled_te: GPIO42<'static>,
    pub panel_touch_rst: GPIO1<'static>,
    pub panel_vci_en: GPIO2<'static>,
    pub sd_spi: SPI3<'static>,
    pub sd_cs: GPIO38<'static>,
    pub sd_mosi: GPIO39<'static>,
    pub sd_miso: GPIO40<'static>,
    pub sd_sclk: GPIO41<'static>,
    pub touch_int: GPIO7<'static>,
    pub imu_int: GPIO8<'static>,
    pub rtc_int: GPIO15<'static>,
    pub adc1: ADC1<'static>,
    pub battery_sense: GPIO4<'static>,
    pub speaker_i2s: I2S0<'static>,
    pub speaker_dma: DMA_CH1<'static>,
    pub speaker_bclk: GPIO16<'static>,
    pub speaker_lrclk: GPIO17<'static>,
    pub speaker_din: GPIO18<'static>,
    pub speaker_sd: GPIO6<'static>,
}

/// Move this board's peripherals out of an `esp_hal::peripherals::Peripherals`.
#[macro_export]
macro_rules! board_resources {
    ($peripherals:ident) => {
        $crate::board::Resources {
            i2c0: $peripherals.I2C0,
            i2c_sda: $peripherals.GPIO47,
            i2c_scl: $peripherals.GPIO48,
            qspi: $peripherals.SPI2,
            qspi_dma: $peripherals.DMA_CH0,
            qspi_cs: $peripherals.GPIO9,
            qspi_clk: $peripherals.GPIO10,
            qspi_d0: $peripherals.GPIO11,
            qspi_d1: $peripherals.GPIO12,
            qspi_d2: $peripherals.GPIO13,
            qspi_d3: $peripherals.GPIO14,
            amoled_rst: $peripherals.GPIO21,
            amoled_te: $peripherals.GPIO42,
            panel_touch_rst: $peripherals.GPIO1,
            panel_vci_en: $peripherals.GPIO2,
            sd_spi: $peripherals.SPI3,
            sd_cs: $peripherals.GPIO38,
            sd_mosi: $peripherals.GPIO39,
            sd_miso: $peripherals.GPIO40,
            sd_sclk: $peripherals.GPIO41,
            touch_int: $peripherals.GPIO7,
            imu_int: $peripherals.GPIO8,
            rtc_int: $peripherals.GPIO15,
            adc1: $peripherals.ADC1,
            battery_sense: $peripherals.GPIO4,
            speaker_i2s: $peripherals.I2S0,
            speaker_dma: $peripherals.DMA_CH1,
            speaker_bclk: $peripherals.GPIO16,
            speaker_lrclk: $peripherals.GPIO17,
            speaker_din: $peripherals.GPIO18,
            speaker_sd: $peripherals.GPIO6,
        }
    };
}

/// The AMOLED's pins and bus.
struct AmoledPins {
    spi: SPI2<'static>,
    dma: DMA_CH0<'static>,
    cs: GPIO9<'static>,
    clk: GPIO10<'static>,
    d0: GPIO11<'static>,
    d1: GPIO12<'static>,
    d2: GPIO13<'static>,
    d3: GPIO14<'static>,
    reset: GPIO21<'static>,
}

/// The microSD card's pins and bus.
struct SdPins {
    spi: SPI3<'static>,
    cs: GPIO38<'static>,
    mosi: GPIO39<'static>,
    miso: GPIO40<'static>,
    sclk: GPIO41<'static>,
}

/// The voice amplifier's pins and I2S unit.
struct SpeakerPins {
    i2s: I2S0<'static>,
    dma: DMA_CH1<'static>,
    bclk: GPIO16<'static>,
    lrclk: GPIO17<'static>,
    din: GPIO18<'static>,
    shutdown: GPIO6<'static>,
}

/// Bring up the I2C bus, display, SD card, touch controller, IMU, battery
/// gauge and voice amplifier.
pub async fn init(resources: Resources) -> Result<Board, BoardError> {
    let speaker = init_speaker(SpeakerPins {
        i2s: resources.speaker_i2s,
        dma: resources.speaker_dma,
        bclk: resources.speaker_bclk,
        lrclk: resources.speaker_lrclk,
        din: resources.speaker_din,
        shutdown: resources.speaker_sd,
    });
    let i2c_bus = init_i2c_bus(resources.i2c0, resources.i2c_sda, resources.i2c_scl)?;
    park_unused_inputs(UnusedPins {
        amoled_te: resources.amoled_te,
        touch_int: resources.touch_int,
        imu_int: resources.imu_int,
        rtc_int: resources.rtc_int,
        panel_touch_rst: resources.panel_touch_rst,
        panel_vci_en: resources.panel_vci_en,
    });

    // The display reset also resets the touch controller, so it comes first.
    let display = init_display(AmoledPins {
        spi: resources.qspi,
        dma: resources.qspi_dma,
        cs: resources.qspi_cs,
        clk: resources.qspi_clk,
        d0: resources.qspi_d0,
        d1: resources.qspi_d1,
        d2: resources.qspi_d2,
        d3: resources.qspi_d3,
        reset: resources.amoled_rst,
    })
    .await?;
    let touch = init_touch(i2c_bus).await;
    let imu = init_imu(i2c_bus).await;

    info!("Configuring SD card...");
    let sd_spi = init_sd_spi(SdPins {
        spi: resources.sd_spi,
        cs: resources.sd_cs,
        mosi: resources.sd_mosi,
        miso: resources.sd_miso,
        sclk: resources.sd_sclk,
    })?;
    let sd_card = embedded_sdmmc::SdCard::new(sd_spi, Delay::new());
    let sd_card_size_bytes = probe_sd_card(&sd_card);

    Ok(Board {
        display,
        sd_card,
        sd_card_size_bytes,
        touch,
        i2c_bus,
        battery: Some(BatteryGauge::new(
            resources.adc1,
            resources.battery_sense,
            BATTERY_DIVIDER,
        )),
        speaker,
        imu,
    })
}

fn init_i2c_bus(
    i2c0: I2C0<'static>,
    sda: GPIO47<'static>,
    scl: GPIO48<'static>,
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

/// Pins this board claims but does not use.
struct UnusedPins {
    amoled_te: GPIO42<'static>,
    touch_int: GPIO7<'static>,
    imu_int: GPIO8<'static>,
    rtc_int: GPIO15<'static>,
    panel_touch_rst: GPIO1<'static>,
    panel_vci_en: GPIO2<'static>,
}

/// Claim the interrupt and TE lines, and the pins reserved for the main
/// board's panel reset and enable, as plain inputs so they are never driven.
/// The reserved pins are only open header pins here, so they are pulled down
/// rather than left floating. They are leaked on purpose: dropping them would
/// return the GPIOs to their reset state.
fn park_unused_inputs(pins: UnusedPins) {
    static PARKED: StaticCell<[Input<'static>; 6]> = StaticCell::new();
    let floating = InputConfig::default();
    let pulled_up = InputConfig::default().with_pull(Pull::Up);
    let pulled_down = InputConfig::default().with_pull(Pull::Down);
    PARKED.init([
        Input::new(pins.amoled_te, floating),
        Input::new(pins.touch_int, pulled_up),
        Input::new(pins.imu_int, floating),
        Input::new(pins.rtc_int, pulled_up),
        Input::new(pins.panel_touch_rst, pulled_down),
        Input::new(pins.panel_vci_en, pulled_down),
    ]);
}

fn qspi_config(frequency: Rate) -> SpiConfig {
    SpiConfig::default()
        .with_frequency(frequency)
        .with_mode(SpiMode::_0)
}

/// Reset the panel, identify its controller, hand the bus to DMA and run
/// the controller's init sequence.
async fn init_display(pins: AmoledPins) -> Result<Display, BoardError> {
    info!("Configuring AMOLED display...");
    let mut spi = Spi::new(
        pins.spi,
        qspi_config(Rate::from_khz(AMOLED_ID_READ_FREQUENCY_KHZ)),
    )
    .map_err(|_| BoardError::SpiBus)?
    .with_sck(pins.clk)
    .with_sio0(pins.d0)
    .with_sio1(pins.d1)
    .with_sio2(pins.d2)
    .with_sio3(pins.d3);
    let mut cs = Output::new(pins.cs, Level::High, OutputConfig::default());
    let mut reset = Output::new(pins.reset, Level::High, OutputConfig::default());

    hardware_reset(&mut reset).await;
    let controller = choose_controller(&mut spi, &mut cs);
    spi.apply_config(&qspi_config(Rate::from_mhz(AMOLED_QSPI_FREQUENCY_MHZ)))
        .map_err(|_| BoardError::SpiBus)?;

    let rx_buffer = dma_rx_buffer!(AMOLED_DMA_RX_BYTES)
        .map_err(|_| BoardError::DmaBuffer { device: "display" })?;
    let tx_buffer = dma_tx_buffer!(AMOLED_REGISTER_TX_BYTES)
        .map_err(|_| BoardError::DmaBuffer { device: "display" })?;
    let pixel_buffers = [
        dma_tx_buffer!(AMOLED_PIXEL_BUFFER_BYTES)
            .map_err(|_| BoardError::DmaBuffer { device: "display" })?,
        dma_tx_buffer!(AMOLED_PIXEL_BUFFER_BYTES)
            .map_err(|_| BoardError::DmaBuffer { device: "display" })?,
    ];
    let spi = spi.with_dma(pins.dma).with_buffers(rx_buffer, tx_buffer);

    let mut display = QspiAmoled::new(spi, cs, controller, DISPLAY_PROFILE.size(), pixel_buffers);
    display
        .init(AMOLED_BRIGHTNESS)
        .await
        .map_err(|_| BoardError::DisplayInit)?;

    // Held high for good: the reset line is shared with the touch controller.
    static AMOLED_RESET: StaticCell<Output<'static>> = StaticCell::new();
    AMOLED_RESET.init(reset);
    info!("Display ready ({:?})", controller);
    Ok(display)
}

/// Apply [`AMOLED_CONTROLLER`], reading the panel's ID when asked to.
fn choose_controller(
    spi: &mut Spi<'static, Blocking>,
    cs: &mut Output<'static>,
) -> PanelController {
    match AMOLED_CONTROLLER {
        ControllerChoice::Fixed(controller) => controller,
        ControllerChoice::Detect => detect_controller(spi, cs),
    }
}

/// Read ID1; like Waveshare's example, anything unrecognised is a CO5300.
fn detect_controller(
    spi: &mut Spi<'static, Blocking>,
    cs: &mut Output<'static>,
) -> PanelController {
    match identify_controller(spi, cs) {
        Ok((id1, controller)) => {
            info!("AMOLED ID1 0x{:02X}: {:?}", id1, controller);
            controller
        }
        Err(e) => {
            warn!("AMOLED ID read failed ({}); assuming CO5300", e);
            PanelController::Co5300
        }
    }
}

async fn init_touch(i2c_bus: &'static I2cBus) -> Touch {
    let mut touch = Ft3168::new(AsyncI2cDevice::new(i2c_bus), DISPLAY_PROFILE.width_px());
    match touch.init().await {
        Ok(()) => info!("Touch controller ready"),
        Err(e) => warn!("Touch controller did not answer: {:?}", e),
    }
    touch
}

/// Bring the IMU up and log one sample.
async fn init_imu(i2c_bus: &'static I2cBus) -> Option<Imu> {
    let mut imu = match Qmi8658::init(AsyncI2cDevice::new(i2c_bus)).await {
        Ok(imu) => imu,
        Err(e) => {
            warn!("IMU unavailable: {:?}", e);
            return None;
        }
    };
    match imu.read().await {
        Ok(sample) => info!(
            "IMU ready at 0x{:02X}: accel {:?} g, gyro {:?} dps",
            imu.address(),
            sample.acceleration_g,
            sample.angular_rate_dps
        ),
        Err(e) => warn!("IMU read failed: {:?}", e),
    }
    Some(imu)
}

fn init_sd_spi(pins: SdPins) -> Result<SdCardSpi, BoardError> {
    let spi = Spi::new(
        pins.spi,
        SpiConfig::default()
            .with_frequency(Rate::from_mhz(SD_SPI_FREQUENCY_MHZ))
            .with_mode(SpiMode::_0),
    )
    .map_err(|_| BoardError::SpiBus)?
    .with_sck(pins.sclk)
    .with_mosi(pins.mosi)
    .with_miso(pins.miso);
    let cs = Output::new(pins.cs, Level::High, OutputConfig::default());
    ExclusiveDevice::new(spi, cs, Delay::new())
        .map_err(|_| BoardError::SpiDevice { device: "SD card" })
}

/// Claim SD (low: amplifier off) and set up I2S0 for the amplifier. The
/// device runs silent when the I2S unit refuses the configuration.
fn init_speaker(pins: SpeakerPins) -> Option<Max98357a> {
    info!("Configuring speaker...");
    let shutdown = Output::new(pins.shutdown, Level::Low, OutputConfig::default());
    let i2s = match I2s::new(pins.i2s, pins.dma, max98357a::i2s_config()) {
        Ok(i2s) => i2s.into_async(),
        Err(e) => {
            warn!("Speaker unavailable: I2S configuration rejected ({:?})", e);
            return None;
        }
    };
    let tx = i2s
        .i2s_tx
        .with_bclk(pins.bclk)
        .with_ws(pins.lrclk)
        .with_dout(pins.din)
        .build();
    // Cannot panic: the sizes are checked at compile time in `max98357a`.
    let buffer = dma_tx_stream_buffer!(STREAM_BUFFER_BYTES, STREAM_CHUNK_BYTES);
    info!("Speaker ready (MAX98357A on I2S0)");
    Some(Max98357a::new(tx, buffer, shutdown))
}
