//! Firmware-specific application state extensions
//!
//! Re-exports the hardware-independent app state from `baro_core` with the
//! board's concrete types.

// Re-export all shared app state types from baro-core
pub use baro_core::app_state::*;

use crate::board::SdCardSpi;
use crate::time_source::SimpleTimeSource;
use esp_hal::delay::Delay;

/// The application state as this firmware builds it: the board's SD card
/// behind its SPI device.
pub type FirmwareState = GlobalStateType<'static, SdCardSpi, Delay, SimpleTimeSource>;
