//! The newest reading of every sensor, each with the time it was read.
//!
//! Every sensor is read on its own schedule and writes here; samples are
//! built from here at the storage cadence. A reading older than its sensor's
//! schedule allows is missing in a sample: the sensor has stopped being read,
//! and its last value no longer says anything about the room.

use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Duration, Instant};

use crate::storage::{MAX_SENSORS, MISSING_READING};

/// One slot of the values array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slot {
    value: i32,
    read_at: Instant,
    /// Oldest the value may be and still count.
    max_age: Duration,
}

const EMPTY_SLOT: Slot = Slot {
    value: MISSING_READING,
    read_at: Instant::from_ticks(0),
    max_age: Duration::from_ticks(0),
};

/// The newest reading in every slot of the values array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatestReadings {
    slots: [Slot; MAX_SENSORS],
}

impl Default for LatestReadings {
    fn default() -> Self {
        Self::new()
    }
}

impl LatestReadings {
    /// Every slot missing.
    pub const fn new() -> Self {
        Self {
            slots: [EMPTY_SLOT; MAX_SENSORS],
        }
    }

    /// Store `values` in the slots from `start`, read at `read_at`, to count
    /// until they are older than `max_age`. Values past the array are
    /// dropped.
    pub fn record(&mut self, start: usize, values: &[i32], read_at: Instant, max_age: Duration) {
        for (slot, &value) in self.slots.iter_mut().skip(start).zip(values) {
            *slot = Slot {
                value,
                read_at,
                max_age,
            };
        }
    }

    /// Mark `count` slots from `start` missing: their sensor's last read
    /// failed.
    pub fn forget(&mut self, start: usize, count: usize) {
        for slot in self.slots.iter_mut().skip(start).take(count) {
            *slot = EMPTY_SLOT;
        }
    }

    /// The values array at `now`: each slot's newest value, or
    /// [`MISSING_READING`] where there is none or it is too old.
    pub fn snapshot(&self, now: Instant) -> [i32; MAX_SENSORS] {
        core::array::from_fn(|index| {
            let slot = &self.slots[index];
            if slot.value != MISSING_READING && Self::is_fresh(slot, now) {
                slot.value
            } else {
                MISSING_READING
            }
        })
    }

    /// How old the value in slot `index` is at `now`, if it has one.
    pub fn age(&self, index: usize, now: Instant) -> Option<Duration> {
        let slot = self.slots.get(index)?;
        (slot.value != MISSING_READING).then(|| now.saturating_duration_since(slot.read_at))
    }

    fn is_fresh(slot: &Slot, now: Instant) -> bool {
        now.saturating_duration_since(slot.read_at) <= slot.max_age
    }
}

/// Cross-task home of the [`LatestReadings`].
pub struct LatestReadingsStore {
    readings: Mutex<CriticalSectionRawMutex, RefCell<LatestReadings>>,
}

impl Default for LatestReadingsStore {
    fn default() -> Self {
        Self::new()
    }
}

impl LatestReadingsStore {
    pub const fn new() -> Self {
        Self {
            readings: Mutex::new(RefCell::new(LatestReadings::new())),
        }
    }

    pub fn record(&self, start: usize, values: &[i32], read_at: Instant, max_age: Duration) {
        self.readings.lock(|readings| {
            readings
                .borrow_mut()
                .record(start, values, read_at, max_age)
        });
    }

    pub fn forget(&self, start: usize, count: usize) {
        self.readings
            .lock(|readings| readings.borrow_mut().forget(start, count));
    }

    pub fn snapshot(&self, now: Instant) -> [i32; MAX_SENSORS] {
        self.readings
            .lock(|readings| readings.borrow().snapshot(now))
    }
}

/// The newest reading of every sensor the firmware reads.
pub static LATEST_READINGS: LatestReadingsStore = LatestReadingsStore::new();

#[cfg(test)]
mod tests {
    use super::*;

    fn at(millis: u64) -> Instant {
        Instant::from_millis(millis)
    }

    const TEN_SECONDS: Duration = Duration::from_secs(10);

    #[test]
    fn nothing_read_is_missing() {
        assert_eq!(
            LatestReadings::new().snapshot(at(0)),
            [MISSING_READING; MAX_SENSORS]
        );
    }

    #[test]
    fn a_reading_lands_in_its_slots() {
        let mut latest = LatestReadings::new();
        latest.record(0, &[21_500, 40_000], at(1_000), TEN_SECONDS);
        latest.record(4, &[101_325_000], at(2_000), TEN_SECONDS);
        let values = latest.snapshot(at(3_000));
        assert_eq!(
            &values[..5],
            &[
                21_500,
                40_000,
                MISSING_READING,
                MISSING_READING,
                101_325_000
            ]
        );
        assert_eq!(latest.age(0, at(3_000)), Some(Duration::from_millis(2_000)));
        assert_eq!(latest.age(2, at(3_000)), None);
    }

    #[test]
    fn a_reading_counts_until_its_age_limit_and_not_after() {
        let mut latest = LatestReadings::new();
        latest.record(2, &[764_000], at(5_000), TEN_SECONDS);
        assert_eq!(latest.snapshot(at(15_000))[2], 764_000);
        assert_eq!(latest.snapshot(at(15_001))[2], MISSING_READING);
    }

    #[test]
    fn each_sensor_has_its_own_age_limit() {
        let mut latest = LatestReadings::new();
        latest.record(2, &[764_000], at(0), Duration::from_secs(45));
        latest.record(3, &[120_000], at(0), Duration::from_secs(3));
        let values = latest.snapshot(at(20_000));
        assert_eq!(values[2], 764_000);
        assert_eq!(values[3], MISSING_READING);
    }

    #[test]
    fn a_failed_read_makes_its_slots_missing_at_once() {
        let mut latest = LatestReadings::new();
        latest.record(0, &[21_500, 40_000], at(0), TEN_SECONDS);
        latest.forget(0, 2);
        assert_eq!(latest.snapshot(at(1))[..2], [MISSING_READING; 2]);
    }

    #[test]
    fn a_newer_reading_replaces_the_older() {
        let mut latest = LatestReadings::new();
        latest.record(3, &[1_000], at(0), TEN_SECONDS);
        latest.record(3, &[2_000], at(9_000), TEN_SECONDS);
        assert_eq!(latest.snapshot(at(18_000))[3], 2_000);
    }

    #[test]
    fn values_past_the_array_are_dropped() {
        let mut latest = LatestReadings::new();
        latest.record(MAX_SENSORS - 1, &[1, 2], at(0), TEN_SECONDS);
        assert_eq!(latest.snapshot(at(0))[MAX_SENSORS - 1], 1);
    }
}
