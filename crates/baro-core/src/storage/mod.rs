pub mod rollup_storage;
pub mod sd_card;

pub mod accumulator;
pub mod manager;

pub use rollup_storage::*;

use sd_card::SdCardManagerError;
use thiserror_no_std::Error;

/// Storage subsystem error type
///
/// Wraps lower-level SD card errors to provide a single error type
/// for the storage manager and its callers.
#[derive(Debug, Error)]
pub enum StorageError {
    #[error("SD card error: {0}")]
    SdCard(#[from] SdCardManagerError),
}

/// Maximum number of sensor values stored per sample
pub const MAX_SENSORS: usize = 20;

/// Stored in a sensor slot that holds no valid reading: the sensor is absent,
/// failed its read, or (in a rollup) delivered no reading in the whole window.
///
/// No sensor produces this value, so it is unambiguous on disk and in RAM.
/// Read slots through [`decode_reading`] (or the `Option` accessors on
/// [`RawSample`] and [`Rollup`]) rather than comparing against it.
pub const MISSING_READING: i32 = i32::MIN;

/// Decode a stored slot: `None` when it holds [`MISSING_READING`].
pub const fn decode_reading(stored: i32) -> Option<i32> {
    if stored == MISSING_READING {
        None
    } else {
        Some(stored)
    }
}

/// Encode a reading for storage: `None` becomes [`MISSING_READING`].
pub const fn encode_reading(reading: Option<i32>) -> i32 {
    match reading {
        Some(value) => value,
        None => MISSING_READING,
    }
}

/// Time window for data aggregation and display
///
/// Defines the different time scales over which sensor data can be viewed.
/// Each window corresponds to specific data tiers and sample counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeWindow {
    /// 1 minute window (6 raw samples at 10s interval)
    OneMinute,
    /// 5 minute window (30 raw samples)
    FiveMinutes,
    /// 30 minute window (raw samples at 10s interval)
    ThirtyMinutes,
    /// 1 hour window (raw samples at 10s interval)
    OneHour,
    /// 12 hour window (12 x 1h rollups)
    TwelveHours,
    /// 1 day window (24 x 1h rollups)
    OneDay,
    /// 1 week window (7 x 1day rollups)
    OneWeek,
}

impl TimeWindow {
    /// Every window, shortest first.
    pub const ALL: [Self; 7] = [
        Self::OneMinute,
        Self::FiveMinutes,
        Self::ThirtyMinutes,
        Self::OneHour,
        Self::TwelveHours,
        Self::OneDay,
        Self::OneWeek,
    ];

    fn position(self) -> usize {
        Self::ALL
            .iter()
            .position(|window| *window == self)
            .unwrap_or(0)
    }

    /// The next shorter window, or `None` from the shortest.
    pub fn shorter(self) -> Option<Self> {
        let index = self.position().checked_sub(1)?;
        Self::ALL.get(index).copied()
    }

    /// The next longer window, or `None` from the longest.
    pub fn longer(self) -> Option<Self> {
        Self::ALL.get(self.position() + 1).copied()
    }

    /// Get a short label for display
    pub const fn label(self) -> &'static str {
        match self {
            Self::OneMinute => "1m",
            Self::FiveMinutes => "5m",
            Self::ThirtyMinutes => "30m",
            Self::OneHour => "1h",
            Self::TwelveHours => "12h",
            Self::OneDay => "1d",
            Self::OneWeek => "1w",
        }
    }

    /// Get the duration of this window in seconds
    pub const fn duration_secs(self) -> u32 {
        match self {
            Self::OneMinute => 60,
            Self::FiveMinutes => 300,
            Self::ThirtyMinutes => 1800,
            Self::OneHour => 3600,
            Self::TwelveHours => 43200,
            Self::OneDay => 86400,
            Self::OneWeek => 604800,
        }
    }

    /// Get the maximum number of data points to store for this window
    pub const fn max_points(self) -> usize {
        match self {
            Self::OneMinute => 6,
            Self::FiveMinutes => 30,
            Self::ThirtyMinutes => 180,
            Self::OneHour => 360,
            Self::TwelveHours => 12,
            Self::OneDay => 24,
            Self::OneWeek => 7,
        }
    }

    /// Determine which rollup tier to use for this time window
    pub const fn preferred_rollup_tier(self) -> RollupTier {
        match self {
            Self::OneMinute | Self::FiveMinutes | Self::ThirtyMinutes => RollupTier::RawSample,
            Self::OneHour => RollupTier::FiveMinute,
            Self::TwelveHours | Self::OneDay => RollupTier::Hourly,
            Self::OneWeek => RollupTier::Daily,
        }
    }
}

/// Rollup tier for identifying which data layer to use
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RollupTier {
    /// Raw samples (10s interval)
    RawSample,
    /// 5-minute rollups
    FiveMinute,
    /// Hourly rollups
    Hourly,
    /// Daily rollups
    Daily,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_round_trip_through_the_missing_sentinel() {
        assert_eq!(decode_reading(encode_reading(None)), None);
        assert_eq!(decode_reading(encode_reading(Some(0))), Some(0));
        assert_eq!(decode_reading(encode_reading(Some(-40_000))), Some(-40_000));
        assert_eq!(encode_reading(None), MISSING_READING);
    }
}

#[cfg(test)]
mod time_window_tests {
    use super::TimeWindow;

    #[test]
    fn windows_step_in_order_and_stop_at_the_ends() {
        assert_eq!(TimeWindow::OneMinute.shorter(), None);
        assert_eq!(TimeWindow::OneWeek.longer(), None);
        for pair in TimeWindow::ALL.windows(2) {
            assert!(pair[0].duration_secs() < pair[1].duration_secs());
            assert_eq!(pair[0].longer(), Some(pair[1]));
            assert_eq!(pair[1].shorter(), Some(pair[0]));
        }
    }
}
