//! Taking up a time when one becomes known: the DS3231 at boot, NTP after
//! every Wi-Fi join.
//!
//! The first time sets the [`clock`] and starts storage on the SD card,
//! which waits for a time because a reading stored under a made-up time
//! could never be placed. A time from NTP is also written to the DS3231,
//! so the next boot has it without a network: [`RtcWriter`] does that on the
//! bus executor, then hands the time to the [`TimeKeeper`], which starts
//! storage and so stays in thread mode.

#[cfg(feature = "rtc-ds3231")]
use baro_core::async_i2c_bus::AsyncI2cDevice;
use baro_core::diagnostics::{
    DEVICE_STATUS, SdCardState, TimeFix, TimeSource, is_plausible_unix_time,
};
#[cfg(feature = "rtc-ds3231")]
use baro_core::sensors::Ds3231Rtc;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
#[cfg(feature = "rtc-ds3231")]
use embassy_time::{Duration, with_timeout};
use log::{error, info, warn};

use crate::app_state::FirmwareState;
use crate::board::I2cBus;
use crate::clock::{self, ClockChange};

/// Longest writing a time to the DS3231 may take before it is given up, so
/// a write that never finishes keeps neither the bus nor the time from the
/// time keeper. A write takes a few milliseconds.
#[cfg(feature = "rtc-ds3231")]
const RTC_WRITE_TIMEOUT: Duration = Duration::from_secs(2);

/// A time NTP gave, once the DS3231 was given it, for the time keeper.
static RTC_HOLDS_NETWORK_TIME: Signal<CriticalSectionRawMutex, u32> = Signal::new();

/// Writes every time NTP gives to the DS3231. It runs on the bus executor:
/// in thread mode a write that had to wait for a card write or a frame
/// would hold the bus, and every sensor off it, for that long.
pub struct RtcWriter {
    // Only the DS3231 is reached through the bus.
    #[cfg_attr(not(feature = "rtc-ds3231"), allow(dead_code))]
    i2c_bus: &'static I2cBus,
}

impl RtcWriter {
    pub fn new(i2c_bus: &'static I2cBus) -> Self {
        Self { i2c_bus }
    }

    /// Write every time NTP gives to the DS3231, then hand it to the time
    /// keeper. `ntp` hands over only plausible times; the check is repeated
    /// here so nothing else can put a wrong time in the DS3231.
    pub async fn run(self) -> ! {
        loop {
            let unix_secs = clock::next_network_time().await;
            if !is_plausible_unix_time(unix_secs) {
                warn!("Implausible network time ignored: {}", unix_secs);
                continue;
            }
            self.write_rtc(unix_secs).await;
            RTC_HOLDS_NETWORK_TIME.signal(unix_secs);
        }
    }

    /// Store `unix_secs` in the DS3231 for the next boot.
    #[cfg(feature = "rtc-ds3231")]
    async fn write_rtc(&self, unix_secs: u32) {
        let write = async {
            match Ds3231Rtc::new(AsyncI2cDevice::new(self.i2c_bus)).await {
                Ok(mut rtc) => rtc.set_unix(unix_secs).await,
                Err(e) => Err(e),
            }
        };
        match with_timeout(RTC_WRITE_TIMEOUT, write).await {
            Ok(Ok(())) => info!("RTC updated from NTP: {}", unix_secs),
            Ok(Err(e)) => error!("Failed to set RTC from NTP: {:?}", e),
            Err(_) => error!(
                "RTC gave no answer in {} ms; time from NTP not written to it",
                RTC_WRITE_TIMEOUT.as_millis()
            ),
        }
    }

    #[cfg(not(feature = "rtc-ds3231"))]
    async fn write_rtc(&self, _unix_secs: u32) {}
}

/// Sets the clock and starts storage when a time becomes known.
pub struct TimeKeeper {
    app_state: &'static FirmwareState,
    // Only the DS3231 is reached through the bus.
    #[cfg_attr(not(feature = "rtc-ds3231"), allow(dead_code))]
    i2c_bus: &'static I2cBus,
    /// Size of the mounted card, 0 without one; reported once storage runs.
    sd_card_size_bytes: u64,
}

impl TimeKeeper {
    pub fn new(
        app_state: &'static FirmwareState,
        i2c_bus: &'static I2cBus,
        sd_card_size_bytes: u64,
    ) -> Self {
        Self {
            app_state,
            i2c_bus,
            sd_card_size_bytes,
        }
    }

    /// The time the DS3231 kept across the last power cycle, if it has a
    /// trustworthy one.
    #[cfg(feature = "rtc-ds3231")]
    pub async fn read_rtc(&self) -> Option<u32> {
        let mut rtc = match Ds3231Rtc::new(AsyncI2cDevice::new(self.i2c_bus)).await {
            Ok(rtc) => rtc,
            Err(e) => {
                error!("DS3231 RTC init failed: {:?}", e);
                return None;
            }
        };
        match rtc.read_unix().await {
            Ok(Some(unix_secs)) if is_plausible_unix_time(unix_secs) => {
                info!("RTC holds a valid time: {}", unix_secs);
                Some(unix_secs)
            }
            Ok(Some(unix_secs)) => {
                warn!("RTC holds an implausible time, ignored: {}", unix_secs);
                None
            }
            Ok(None) => {
                info!("RTC has no valid time yet (never synced)");
                None
            }
            Err(e) => {
                error!("Failed to read RTC: {:?}", e);
                None
            }
        }
    }

    /// Without a DS3231 there is no time across a power cycle.
    #[cfg(not(feature = "rtc-ds3231"))]
    pub async fn read_rtc(&self) -> Option<u32> {
        None
    }

    /// Take up a time from `source`. The first one sets the clock and
    /// starts storage; a later one only moves the clock forward.
    pub async fn adopt(&self, unix_secs: u32, source: TimeSource) {
        let change = clock::set_unix_now(unix_secs);
        info!("Time {} from {:?}: {:?}", unix_secs, source, change);
        if change == ClockChange::Kept {
            return;
        }
        let fix = TimeFix {
            source,
            unix_secs,
            uptime_secs: u64::from(clock::uptime_secs()),
        };
        DEVICE_STATUS.update(|status| status.time = Some(fix));
        if change == ClockChange::FirstSet {
            self.start_storage(unix_secs).await;
        }
    }

    /// Load what the card holds and let readings be stored from now on.
    async fn start_storage(&self, unix_secs: u32) {
        let mut state = self.app_state.lock().await;
        state.time_known = true;
        let Some(storage) = state.storage_manager_mut() else {
            return;
        };
        let sd_card = match storage.init(unix_secs).await {
            Ok(()) => {
                info!("Storage initialized with time: {}", unix_secs);
                SdCardState::Ready {
                    size_bytes: self.sd_card_size_bytes,
                }
            }
            Err(e) => {
                error!("Storage init failed: {:?}", e);
                SdCardState::StorageFailed
            }
        };
        DEVICE_STATUS.update(|status| status.sd_card = Some(sd_card));
    }

    /// Take up every time NTP gives, once [`RtcWriter`] has tried to write
    /// it to the DS3231.
    pub async fn run(self) -> ! {
        loop {
            let unix_secs = RTC_HOLDS_NETWORK_TIME.wait().await;
            self.adopt(unix_secs, TimeSource::Ntp).await;
        }
    }
}
