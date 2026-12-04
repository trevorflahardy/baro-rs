//! Firmware-specific application state extensions
//!
//! Re-exports the hardware-independent app state from `baro_core` and
//! adds the concrete sensor state that reads the board's I2C bus.

mod sensors_state;

pub use sensors_state::*;

// Re-export all shared app state types from baro-core
pub use baro_core::app_state::*;
