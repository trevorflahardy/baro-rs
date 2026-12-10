//! The device's idea of the current Unix time.
//!
//! Until a time source answers, the clock is not set and readings are
//! stamped with seconds since boot. The DS3231 at boot, or NTP after a
//! Wi-Fi join, sets it. Only plausible times reach it
//! (`diagnostics::is_plausible_unix_time`), so one wrong answer far in the
//! future cannot set it.
//!
//! Once set it only moves forward, so stored timestamps never go backwards:
//! rollups are appended to files in time order, and a step back would write
//! a window before one already stored. A later NTP answer behind the clock
//! (the DS3231 ran a little fast) leaves the clock as it is; the clock then
//! runs ahead by that much until the next boot, when the DS3231, which was
//! given the NTP time, is read again.

use core::sync::atomic::{AtomicU32, Ordering};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::Instant;

/// The Unix time of boot while the clock is not set. No real boot happened
/// at the epoch.
const NOT_SET: u32 = 0;

/// The Unix time the device booted at, or [`NOT_SET`].
static UNIX_AT_BOOT_SECS: AtomicU32 = AtomicU32::new(NOT_SET);

/// The newest time an NTP server gave, for the time keeper to take up.
static NETWORK_TIME: Signal<CriticalSectionRawMutex, u32> = Signal::new();

/// How a new time changed the clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockChange {
    /// The clock was not set before.
    FirstSet,
    /// The clock moved forward to the new time.
    MovedForward,
    /// The new time is behind the clock, which keeps its own.
    Kept,
}

/// Whole seconds since boot.
pub fn uptime_secs() -> u32 {
    u32::try_from(Instant::now().as_secs()).unwrap_or(u32::MAX)
}

/// The current Unix time, once the clock is set.
pub fn unix_now() -> Option<u32> {
    let boot = UNIX_AT_BOOT_SECS.load(Ordering::SeqCst);
    (boot != NOT_SET).then(|| boot.saturating_add(uptime_secs()))
}

/// Set the clock to `unix_secs`, unless that would move it back.
pub fn set_unix_now(unix_secs: u32) -> ClockChange {
    let boot = unix_secs.saturating_sub(uptime_secs()).max(NOT_SET + 1);
    let previous = UNIX_AT_BOOT_SECS.fetch_max(boot, Ordering::SeqCst);
    if previous == NOT_SET {
        ClockChange::FirstSet
    } else if boot > previous {
        ClockChange::MovedForward
    } else {
        ClockChange::Kept
    }
}

/// Hand a time an NTP server gave to the time keeper. Never blocks; a time
/// not yet taken up is replaced.
pub fn offer_network_time(unix_secs: u32) {
    NETWORK_TIME.signal(unix_secs);
}

/// Wait for the next time an NTP server gave.
pub async fn next_network_time() -> u32 {
    NETWORK_TIME.wait().await
}
