//! Board support: everything that depends on which PCB the firmware runs on.
//!
//! Exactly one board module is compiled in. Each exposes the same items, so
//! the rest of the firmware never names a pin, a display controller or a
//! touch chip:
//!
//! - `DISPLAY_PROFILE`: geometry of the fitted panel
//! - `Display`, `SdCardSpi`, `Touch`, `BatteryGauge`: concrete driver types
//! - `Resources` and the `board_resources!` macro: the peripherals the board
//!   claims from `esp_hal::init`
//! - `init`: bring-up, returning a [`Board`]
//!
//! | Feature        | Board                                   |
//! |----------------|-----------------------------------------|
//! | *(default)*    | rev A main board (`hardware/`)          |
//! | `board-cores3` | M5Stack CoreS3 SE hand-wired prototype  |

use baro_core::async_i2c_bus::AsyncI2cDevice;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::mutex::Mutex as AsyncMutex;
use embedded_hal_bus::spi::CriticalSectionDevice;
use esp_hal::Async;
use esp_hal::delay::Delay;
use esp_hal::gpio::Output;
use esp_hal::i2c::master::I2c;
use esp_hal::spi::master::Spi;
use thiserror_no_std::Error;

#[cfg(feature = "board-cores3")]
mod cores3;
#[cfg(feature = "board-cores3")]
pub mod dual_mode_pin;
#[cfg(not(feature = "board-cores3"))]
mod rev_a;

#[cfg(feature = "board-cores3")]
pub use cores3::*;
#[cfg(not(feature = "board-cores3"))]
pub use rev_a::*;

/// I2C bus frequency shared by every device on both boards.
pub(crate) const I2C_FREQUENCY_KHZ: u32 = 400;

/// SPI bus frequency for the display and the SD card.
pub(crate) const SPI_FREQUENCY_MHZ: u32 = 40;

/// Scratch buffer the display interface batches pixel data into.
pub(crate) const DISPLAY_SPI_BUFFER_LEN: usize = 512;

/// The async I2C peripheral driver.
pub type I2cDriver = I2c<'static, Async>;

/// The one I2C bus, shared by sensors, RTC and touch behind an async mutex.
pub type I2cBus = AsyncMutex<CriticalSectionRawMutex, I2cDriver>;

/// A handle onto [`I2cBus`] that implements the async `I2c` trait.
pub type SharedI2c = AsyncI2cDevice<'static, I2cDriver>;

/// A chip-select-owning device on the shared SPI bus.
pub type SpiBusDevice = CriticalSectionDevice<'static, Spi<'static, Async>, Output<'static>, Delay>;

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

    #[error("display did not initialize")]
    DisplayInit,
}

/// Initialized hardware handed to the application.
pub struct Board {
    /// Panel driver; matches [`DISPLAY_PROFILE`].
    pub display: Display,
    /// SD card on the shared SPI bus.
    pub sd_card: embedded_sdmmc::SdCard<SdCardSpi, Delay>,
    /// Card capacity in bytes, or 0 when no usable card is inserted.
    pub sd_card_size_bytes: u64,
    /// Touch controller.
    pub touch: Touch,
    /// Shared bus the sensors and the RTC live on.
    pub i2c_bus: &'static I2cBus,
    /// Battery measurement, on boards that can measure it.
    pub battery: Option<BatteryGauge>,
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
