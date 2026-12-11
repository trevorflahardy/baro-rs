//! ESP32-S3 firmware-specific modules for baro-rs
//!
//! This crate contains hardware-specific code that cannot compile on desktop
//! targets: board bring-up, device drivers, the radio, time keeping and
//! concrete sensor state management.

#![no_std]

extern crate alloc;

pub mod app_state;
pub mod board;
pub mod bus_report;
pub mod clock;
pub mod crash;
#[cfg(feature = "render-profile")]
pub mod cycle_counter;
#[cfg(feature = "debug-mailbox")]
pub mod debug_mailbox;
pub mod drivers;
pub mod frame_dump;
pub mod i2c_scan;
pub mod ntp;
pub mod sensing;
pub mod time_source;
pub mod timekeeping;
pub mod touch;
pub mod voice;
pub mod wifi;
