//! Board support: everything that depends on which PCB the firmware runs on.
//!
//! Exactly one board module is compiled in. Each exposes the same items, so
//! the rest of the firmware never names a pin, a display controller or a
//! touch chip:
//!
//! - `DISPLAY_PROFILE`: geometry of the fitted panel
//! - `Display`, `SdCardSpi`, `Touch`, `Imu`, `BatteryGauge`: concrete driver
//!   types
//! - `I2C_DEVICES`: the board's own parts on the shared I2C bus, named and
//!   expected by the boot-time bus scan
//! - [`Board::speaker`]: the MAX98357A voice amplifier, `None` on boards
//!   without one
//! - [`Board::imu`]: the motion sensor, `None` when the board has none or it
//!   did not answer
//! - `Resources` and the `board_resources!` macro: the peripherals the board
//!   claims from `esp_hal::init`
//! - `init`: bring-up, returning a [`Board`]
//!
//! | Feature            | Board                                       |
//! |--------------------|---------------------------------------------|
//! | `board-amoled-143` | Waveshare ESP32-S3-Touch-AMOLED-1.43        |
//!
//! Exactly one is enabled; `make` picks it through `BOARD`. The main board in
//! `hardware/` gets its own module here once it carries a display.

use baro_core::async_i2c_bus::AsyncI2cDevice;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::mutex::Mutex as AsyncMutex;
use esp_hal::Async;
use esp_hal::delay::Delay;
use esp_hal::i2c::master::I2c;
use thiserror_no_std::Error;

use crate::drivers::max98357a::Max98357a;

mod battery;

#[cfg(feature = "board-amoled-143")]
mod waveshare_amoled_143;

#[cfg(not(feature = "board-amoled-143"))]
compile_error!("select a board: `make fw BOARD=amoled-143`");

pub use battery::BatteryGauge;
#[cfg(feature = "board-amoled-143")]
pub use waveshare_amoled_143::*;

/// I2C bus frequency shared by every device on the bus.
pub(crate) const I2C_FREQUENCY_KHZ: u32 = 400;

/// The async I2C peripheral driver.
pub type I2cDriver = I2c<'static, Async>;

/// The one I2C bus, shared by sensors, RTC and touch behind an async mutex.
pub type I2cBus = AsyncMutex<CriticalSectionRawMutex, I2cDriver>;

/// A handle onto [`I2cBus`] that implements the async `I2c` trait.
pub type SharedI2c = AsyncI2cDevice<'static, I2cDriver>;

/// Failure while bringing the board up.
///
/// Peripherals the device can run without (sensors, touch, SD card) are
/// reported in the log instead; only what makes the board unusable is here.
#[derive(Debug, Error)]
pub enum BoardError {
    #[error("I2C bus configuration rejected")]
    I2cBus,

    #[error("SPI bus configuration rejected")]
    SpiBus,

    #[error("SPI chip-select for {device} could not be driven")]
    SpiDevice { device: &'static str },

    #[error("DMA buffer for {device} could not be set up")]
    DmaBuffer { device: &'static str },

    #[error("display did not initialize")]
    DisplayInit,
}

/// Initialized hardware handed to the application.
pub struct Board {
    /// Panel driver; matches [`DISPLAY_PROFILE`].
    pub display: Display,
    /// SD card on the board's SPI bus.
    pub sd_card: embedded_sdmmc::SdCard<SdCardSpi, Delay>,
    /// Card capacity in bytes, or 0 when no usable card is inserted.
    pub sd_card_size_bytes: u64,
    /// Touch controller.
    pub touch: Touch,
    /// Shared bus the sensors and the RTC live on.
    pub i2c_bus: &'static I2cBus,
    /// Battery measurement, on boards that can measure it.
    pub battery: Option<BatteryGauge>,
    /// Voice amplifier, on boards that have one.
    pub speaker: Option<Max98357a>,
    /// Motion sensor, on boards that have one and where it answered.
    pub imu: Option<Imu>,
}

/// Read the card capacity, logging why when it is unavailable.
pub(crate) fn probe_sd_card<S>(sd_card: &embedded_sdmmc::SdCard<S, Delay>) -> u64
where
    S: embedded_hal::spi::SpiDevice<u8>,
{
    match sd_card.num_bytes() {
        Ok(size) => {
            log::info!("SD card ready (size: {} bytes)", size);
            size
        }
        Err(e) => {
            log::warn!("SD card unavailable: {:?}", e);
            0
        }
    }
}
