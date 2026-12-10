//! A snapshot of the device's own state, and the store tasks publish it to.
//!
//! [`DeviceStatus`] is plain data: the firmware fills it from the hardware
//! and the simulator with mock values. Each field a task has not reported
//! yet is `None`, which the diagnostics page shows as `--`.
//!
//! Tasks write into [`DEVICE_STATUS`] as facts become known; the display
//! manager takes a snapshot when a page wants one. The store is a blocking
//! mutex held only for a copy, so any task may use it at any time.

use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use heapless::Vec;

use super::frame_stats::FrameReport;
use super::motion::MotionReading;
use super::panic_record::PanicMessage;
use super::reset::ResetCause;
use crate::power::BatteryStatus;

/// Most I2C devices a status can list.
pub const MAX_I2C_DEVICES: usize = 10;

/// Whether one expected I2C device answered the boot scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I2cDevicePresence {
    pub name: &'static str,
    pub present: bool,
}

/// State of the SD card and the storage on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdCardState {
    /// No usable card answered.
    Missing,
    /// A card is mounted.
    Ready { size_bytes: u64 },
    /// A card answered but storage on it could not be initialized.
    StorageFailed,
    /// A card is mounted, but the time is unknown, so nothing is written:
    /// a reading stored under a made-up time could never be placed.
    NoClock,
}

/// State of the Wi-Fi link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiLink {
    /// The firmware was built without a network name.
    NotConfigured,
    /// A network is configured but the device is not on it.
    Offline,
    /// Joined; the address is known once DHCP has answered.
    Connected { ipv4: Option<[u8; 4]> },
}

/// Where the device's idea of the time came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeSource {
    Ntp,
    /// The DS3231 real-time clock.
    Rtc,
}

impl TimeSource {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ntp => "NTP",
            Self::Rtc => "DS3231",
        }
    }
}
/// 2025-01-01T00:00:00Z. A Unix time earlier than this is not a real time:
/// it is seconds counted from boot by a device that never learned the time.
pub const EARLIEST_PLAUSIBLE_UNIX_SECS: u32 = 1_735_689_600;

/// A known time: the Unix time at one moment of the device's uptime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeFix {
    pub source: TimeSource,
    pub unix_secs: u32,
    /// Uptime at which `unix_secs` was the time.
    pub uptime_secs: u64,
}

/// Heap occupancy in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeapUsage {
    pub used_bytes: u32,
    pub free_bytes: u32,
    /// Free bytes of internal RAM, which drivers and the radio need.
    pub internal_free_bytes: u32,
}

/// How many sensors delivered a reading in the last read cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SensorCount {
    pub answering: u8,
    pub total: u8,
}

/// Everything the device knows about itself.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceStatus {
    pub firmware_version: Option<&'static str>,
    pub uptime_secs: Option<u64>,
    pub reset_cause: Option<ResetCause>,
    /// Message of the panic that caused the last reboot, if one did.
    pub last_panic: Option<PanicMessage>,
    /// Expected I2C devices, in the order they are listed on screen. Empty
    /// until the bus has been scanned.
    pub i2c_devices: Vec<I2cDevicePresence, MAX_I2C_DEVICES>,
    pub sd_card: Option<SdCardState>,
    pub wifi: Option<WifiLink>,
    /// `None` while the device has no trustworthy clock.
    pub time: Option<TimeFix>,
    pub heap: Option<HeapUsage>,
    /// `None` when no battery is connected or none has been measured.
    pub battery: Option<BatteryStatus>,
    pub sensors: Option<SensorCount>,
    pub frames: Option<FrameReport>,
    /// `None` on a device without a motion sensor, and while it gives no
    /// reading.
    pub motion: Option<MotionReading>,
}

impl Default for DeviceStatus {
    fn default() -> Self {
        Self::unknown()
    }
}

impl DeviceStatus {
    /// A status with nothing reported yet.
    pub const fn unknown() -> Self {
        Self {
            firmware_version: None,
            uptime_secs: None,
            reset_cause: None,
            last_panic: None,
            i2c_devices: Vec::new(),
            sd_card: None,
            wifi: None,
            time: None,
            heap: None,
            battery: None,
            sensors: None,
            frames: None,
            motion: None,
        }
    }

    /// The current Unix time: the last fix advanced by the uptime since.
    pub fn unix_time(&self) -> Option<u64> {
        let fix = self.time?;
        let elapsed = self.uptime_secs?.saturating_sub(fix.uptime_secs);
        Some(u64::from(fix.unix_secs) + elapsed)
    }
}

/// Cross-task home of the [`DeviceStatus`].
pub struct DeviceStatusStore {
    status: Mutex<CriticalSectionRawMutex, RefCell<DeviceStatus>>,
}

impl Default for DeviceStatusStore {
    fn default() -> Self {
        Self::new()
    }
}

impl DeviceStatusStore {
    pub const fn new() -> Self {
        Self {
            status: Mutex::new(RefCell::new(DeviceStatus::unknown())),
        }
    }

    /// Change the status in place. `change` runs inside a critical section,
    /// so it must only assign fields.
    pub fn update(&self, change: impl FnOnce(&mut DeviceStatus)) {
        self.status.lock(|status| {
            if let Ok(mut status) = status.try_borrow_mut() {
                change(&mut status);
            }
        });
    }

    /// A copy of the status as it is now.
    pub fn snapshot(&self) -> DeviceStatus {
        self.status.lock(|status| {
            status
                .try_borrow()
                .map(|status| status.clone())
                .unwrap_or_default()
        })
    }
}

/// The device's status, written by the tasks that learn each fact.
pub static DEVICE_STATUS: DeviceStatusStore = DeviceStatusStore::new();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_known_before_it_is_reported() {
        let status = DeviceStatusStore::new().snapshot();
        assert_eq!(status, DeviceStatus::unknown());
        assert_eq!(status.unix_time(), None);
    }

    #[test]
    fn updates_from_different_tasks_accumulate() {
        let store = DeviceStatusStore::new();
        store.update(|status| status.uptime_secs = Some(12));
        store.update(|status| status.sd_card = Some(SdCardState::Missing));

        let status = store.snapshot();
        assert_eq!(status.uptime_secs, Some(12));
        assert_eq!(status.sd_card, Some(SdCardState::Missing));
    }

    #[test]
    fn the_time_runs_on_from_the_last_fix() {
        let mut status = DeviceStatus::unknown();
        status.time = Some(TimeFix {
            source: TimeSource::Ntp,
            unix_secs: 1_000_000,
            uptime_secs: 8,
        });
        assert_eq!(status.unix_time(), None, "uptime not reported yet");

        status.uptime_secs = Some(68);
        assert_eq!(status.unix_time(), Some(1_000_060));
    }
}
