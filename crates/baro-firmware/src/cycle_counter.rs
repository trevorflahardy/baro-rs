//! The core's cycle counter as the clock of the render profiler
//! (`baro_core::diagnostics::render_profile`).
//!
//! `xtensa_lx::timer::get_cycle_count` reads the CCOUNT special register
//! through a safe, stable function, so no inline assembly is needed here.
//! CCOUNT counts CPU clock cycles on the core that reads it and wraps every
//! 2^32 cycles (about 18 s at 240 MHz); the profiler takes differences with
//! wrapping arithmetic. Rendering runs on the display task, on one core.
//!
//! Only built with the `render-profile` feature.

use baro_core::diagnostics::render_profile::{CycleCounter, register_cycle_counter};

/// Make the profiler count cycles; call once the CPU clock is set.
pub fn register() {
    register_cycle_counter(CycleCounter {
        read: xtensa_lx::timer::get_cycle_count,
        cpu_mhz: esp_hal::clock::cpu_clock().as_mhz(),
    });
}
