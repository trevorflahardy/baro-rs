//! How each sensor's reads went over a window: how many answered, failed or
//! were given up, how far apart they started, how late against their
//! schedule and how long they took. Logged with the heartbeat, so a schedule
//! that drifts or a sensor that slows down shows in the log.

use core::cell::RefCell;
use core::fmt;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Duration, Instant};

const MICROS_PER_MILLI: u64 = 1_000;
const MILLIS_PER_SEC: u64 = 1_000;

/// A sensor chip the firmware reads on its own schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SensorChip {
    Sht40,
    Scd41,
    Bh1750,
    Bmp388,
}

impl SensorChip {
    /// Number of chips; the size of [`SensorReadStatsStore`]'s table.
    pub const COUNT: usize = 4;

    pub const ALL: [SensorChip; Self::COUNT] = [
        SensorChip::Sht40,
        SensorChip::Scd41,
        SensorChip::Bh1750,
        SensorChip::Bmp388,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Sht40 => "SHT40",
            Self::Scd41 => "SCD41",
            Self::Bh1750 => "BH1750",
            Self::Bmp388 => "BMP388",
        }
    }

    const fn slot(self) -> usize {
        match self {
            Self::Sht40 => 0,
            Self::Scd41 => 1,
            Self::Bh1750 => 2,
            Self::Bmp388 => 3,
        }
    }
}

/// How one read ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadOutcome {
    Answered,
    Failed,
    /// The read did not finish within its timeout and was given up.
    GivenUp,
}

/// When one read was due, began and ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadTiming {
    /// The start the schedule set for it.
    pub planned: Instant,
    pub started: Instant,
    pub finished: Instant,
}

/// One sensor's reads over a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReadStats {
    pub answered: u32,
    pub failed: u32,
    pub given_up: u32,
    /// Starts the schedule dropped because a read before them overran.
    pub missed_starts: u32,
    /// Shortest and longest time between two consecutive starts; the first
    /// read of a window is measured from the last one of the window before.
    pub shortest_gap: Option<Duration>,
    pub longest_gap: Option<Duration>,
    /// Latest a read began after its planned start.
    pub latest_start: Duration,
    pub total_read: Duration,
    pub longest_read: Duration,
    previous_start: Option<Instant>,
}

impl ReadStats {
    pub fn reads(&self) -> u32 {
        self.answered + self.failed + self.given_up
    }

    pub fn record(&mut self, timing: ReadTiming, outcome: ReadOutcome) {
        match outcome {
            ReadOutcome::Answered => self.answered += 1,
            ReadOutcome::Failed => self.failed += 1,
            ReadOutcome::GivenUp => self.given_up += 1,
        }
        if let Some(previous) = self.previous_start {
            let gap = timing.started.saturating_duration_since(previous);
            self.shortest_gap = Some(self.shortest_gap.map_or(gap, |shortest| shortest.min(gap)));
            self.longest_gap = Some(self.longest_gap.map_or(gap, |longest| longest.max(gap)));
        }
        self.previous_start = Some(timing.started);
        let late = timing.started.saturating_duration_since(timing.planned);
        self.latest_start = self.latest_start.max(late);
        let read = timing.finished.saturating_duration_since(timing.started);
        self.total_read += read;
        self.longest_read = self.longest_read.max(read);
    }

    pub fn record_missed_starts(&mut self, missed: u32) {
        self.missed_starts = self.missed_starts.saturating_add(missed);
    }

    /// The window so far, and start a new one that measures its first gap
    /// from the last start of this one.
    fn take(&mut self) -> Self {
        let window = *self;
        *self = Self {
            previous_start: self.previous_start,
            ..Self::default()
        };
        window
    }
}

/// Cross-task home of every sensor's [`ReadStats`].
pub struct SensorReadStatsStore {
    stats: Mutex<CriticalSectionRawMutex, RefCell<[ReadStats; SensorChip::COUNT]>>,
}

impl Default for SensorReadStatsStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SensorReadStatsStore {
    pub const fn new() -> Self {
        Self {
            stats: Mutex::new(RefCell::new(
                [ReadStats {
                    answered: 0,
                    failed: 0,
                    given_up: 0,
                    missed_starts: 0,
                    shortest_gap: None,
                    longest_gap: None,
                    latest_start: Duration::from_ticks(0),
                    total_read: Duration::from_ticks(0),
                    longest_read: Duration::from_ticks(0),
                    previous_start: None,
                }; SensorChip::COUNT],
            )),
        }
    }

    pub fn record(&self, chip: SensorChip, timing: ReadTiming, outcome: ReadOutcome) {
        self.stats
            .lock(|stats| stats.borrow_mut()[chip.slot()].record(timing, outcome));
    }

    pub fn record_missed_starts(&self, chip: SensorChip, missed: u32) {
        if missed > 0 {
            self.stats
                .lock(|stats| stats.borrow_mut()[chip.slot()].record_missed_starts(missed));
        }
    }

    /// Every chip's window so far, in [`SensorChip::ALL`] order, and start
    /// new windows.
    pub fn take(&self) -> [ReadStats; SensorChip::COUNT] {
        self.stats.lock(|stats| {
            let mut stats = stats.borrow_mut();
            core::array::from_fn(|slot| stats[slot].take())
        })
    }
}

/// Every sensor's reads.
pub static SENSOR_READ_STATS: SensorReadStatsStore = SensorReadStatsStore::new();

/// Formats one chip's window as part of a log line:
/// `SHT40 6 ok, 0 failed, 0 given up, 0 missed; every 10.000-10.003 s, late
/// max 2 ms; read avg 10 ms max 12 ms`.
pub struct ReadStatsReport<'a> {
    pub chip: SensorChip,
    pub stats: &'a ReadStats,
}

impl fmt::Display for ReadStatsReport<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let stats = self.stats;
        write!(
            f,
            "{} {} ok, {} failed, {} given up, {} missed",
            self.chip.name(),
            stats.answered,
            stats.failed,
            stats.given_up,
            stats.missed_starts
        )?;
        if let (Some(shortest), Some(longest)) = (stats.shortest_gap, stats.longest_gap) {
            f.write_str("; every ")?;
            write_secs(f, shortest)?;
            f.write_str("-")?;
            write_secs(f, longest)?;
            f.write_str(" s")?;
        }
        if stats.reads() == 0 {
            return Ok(());
        }
        let average_read = stats.total_read / stats.reads();
        write!(
            f,
            ", late max {} ms; read avg {} ms max {} ms",
            stats.latest_start.as_millis(),
            average_read.as_millis(),
            stats.longest_read.as_millis()
        )
    }
}

/// Seconds to the millisecond.
fn write_secs(f: &mut fmt::Formatter<'_>, duration: Duration) -> fmt::Result {
    let millis = duration.as_micros() / MICROS_PER_MILLI;
    write!(
        f,
        "{}.{:03}",
        millis / MILLIS_PER_SEC,
        millis % MILLIS_PER_SEC
    )
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::string::ToString;

    use super::*;

    fn at(millis: u64) -> Instant {
        Instant::from_millis(millis)
    }

    fn timing(planned: u64, started: u64, finished: u64) -> ReadTiming {
        ReadTiming {
            planned: at(planned),
            started: at(started),
            finished: at(finished),
        }
    }

    #[test]
    fn reads_are_counted_by_outcome() {
        let mut stats = ReadStats::default();
        stats.record(timing(0, 0, 10), ReadOutcome::Answered);
        stats.record(timing(1_000, 1_000, 1_010), ReadOutcome::Failed);
        stats.record(timing(2_000, 2_000, 4_000), ReadOutcome::GivenUp);
        assert_eq!((stats.answered, stats.failed, stats.given_up), (1, 1, 1));
        assert_eq!(stats.reads(), 3);
        assert_eq!(stats.longest_read, Duration::from_millis(2_000));
    }

    #[test]
    fn gaps_and_lateness_are_measured_from_the_starts() {
        let mut stats = ReadStats::default();
        stats.record(timing(0, 2, 12), ReadOutcome::Answered);
        stats.record(timing(1_000, 1_001, 1_011), ReadOutcome::Answered);
        stats.record(timing(2_000, 2_030, 2_040), ReadOutcome::Answered);
        assert_eq!(stats.shortest_gap, Some(Duration::from_millis(999)));
        assert_eq!(stats.longest_gap, Some(Duration::from_millis(1_029)));
        assert_eq!(stats.latest_start, Duration::from_millis(30));
    }

    #[test]
    fn a_new_window_measures_its_first_gap_from_the_last_start() {
        let store = SensorReadStatsStore::new();
        store.record(SensorChip::Bh1750, timing(0, 0, 10), ReadOutcome::Answered);
        let first = store.take()[SensorChip::Bh1750.slot()];
        assert_eq!(first.reads(), 1);
        assert_eq!(first.shortest_gap, None);

        store.record(
            SensorChip::Bh1750,
            timing(1_000, 1_004, 1_010),
            ReadOutcome::Answered,
        );
        let second = store.take()[SensorChip::Bh1750.slot()];
        assert_eq!(second.reads(), 1);
        assert_eq!(second.shortest_gap, Some(Duration::from_millis(1_004)));
        assert_eq!(store.take()[SensorChip::Sht40.slot()].reads(), 0);
    }

    #[test]
    fn missed_starts_are_counted() {
        let store = SensorReadStatsStore::new();
        store.record_missed_starts(SensorChip::Scd41, 2);
        store.record_missed_starts(SensorChip::Scd41, 0);
        assert_eq!(store.take()[SensorChip::Scd41.slot()].missed_starts, 2);
    }

    #[test]
    fn the_report_states_counts_gaps_and_times() {
        let mut stats = ReadStats::default();
        stats.record(timing(0, 0, 10), ReadOutcome::Answered);
        stats.record(timing(10_000, 10_003, 10_015), ReadOutcome::Answered);
        stats.record_missed_starts(1);
        let report = ReadStatsReport {
            chip: SensorChip::Sht40,
            stats: &stats,
        };
        assert_eq!(
            report.to_string(),
            "SHT40 2 ok, 0 failed, 0 given up, 1 missed; every 10.003-10.003 s, \
             late max 3 ms; read avg 11 ms max 12 ms"
        );
    }

    #[test]
    fn a_window_without_reads_says_so() {
        let report = ReadStatsReport {
            chip: SensorChip::Scd41,
            stats: &ReadStats::default(),
        };
        assert_eq!(
            report.to_string(),
            "SCD41 0 ok, 0 failed, 0 given up, 0 missed"
        );
    }
}
