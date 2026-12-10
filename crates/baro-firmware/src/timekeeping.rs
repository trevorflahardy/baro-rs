//! Taking up a time when one becomes known: the DS3231 at boot, NTP after
//! every Wi-Fi join.
//!
//! The first time sets the [`clock`] and starts storage on the SD card,
//! which waits for a time because a reading stored under a made-up time
//! could never be placed. A time from NTP is also written to the DS3231,
//! so the next boot has it without a network.

#[cfg(feature = "rtc-ds3231")]
use baro_core::async_i2c_bus::AsyncI2cDevice;
use baro_core::diagnostics::{
    DEVICE_STATUS, SdCardState, TimeFix, TimeSource, is_plausible_unix_time,
};
#[cfg(feature = "rtc-ds3231")]
use baro_core::sensors::Ds3231Rtc;
use log::{error, info, warn};

use crate::app_state::FirmwareState;
use crate::board::I2cBus;
use crate::clock::{self, ClockChange};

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

    /// Store `unix_secs` in the DS3231 for the next boot.
    #[cfg(feature = "rtc-ds3231")]
    async fn write_rtc(&self, unix_secs: u32) {
        let written = match Ds3231Rtc::new(AsyncI2cDevice::new(self.i2c_bus)).await {
            Ok(mut rtc) => rtc.set_unix(unix_secs).await,
            Err(e) => Err(e),
        };
        match written {
            Ok(()) => info!("RTC updated from NTP: {}", unix_secs),
            Err(e) => error!("Failed to set RTC from NTP: {:?}", e),
        }
    }

    #[cfg(not(feature = "rtc-ds3231"))]
    async fn write_rtc(&self, _unix_secs: u32) {}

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

    /// Take up every time NTP gives, writing it to the DS3231 as well.
    /// `ntp` hands over only plausible times; the check is repeated here so
    /// nothing else can put a wrong time in the DS3231.
    pub async fn run(self) -> ! {
        loop {
            let unix_secs = clock::next_network_time().await;
            if !is_plausible_unix_time(unix_secs) {
                warn!("Implausible network time ignored: {}", unix_secs);
                continue;
            }
            self.write_rtc(unix_secs).await;
            self.adopt(unix_secs, TimeSource::Ntp).await;
        }
    }
}
