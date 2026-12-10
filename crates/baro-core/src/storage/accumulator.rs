use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, pubsub::Publisher};

extern crate alloc;
use alloc::vec::Vec;

use super::{MAX_SENSORS, MISSING_READING, RawSample, Rollup};

/// Channel capacity for pub-sub events
/// Set to 8 to handle bursts without blocking the sensor task
pub const EVENT_CHANNEL_CAPACITY: usize = 8;

/// Number of subscribers that can listen to rollup events
/// - Subscriber 0: StorageManager (SD card writer + RAM buffers)
/// - Subscriber 1: UI rendering task
pub const EVENT_SUBSCRIBERS: usize = 2;

/// Number of publishers (just the sensor task)
pub const EVENT_PUBLISHERS: usize = 1;

/// Events published by the accumulator to notify subscribers of new data
#[derive(Debug, Clone, Copy)]
pub enum RollupEvent {
    /// A new raw sample was recorded
    RawSample(RawSample),
    /// A 5-minute rollup was completed
    Rollup5m(Rollup),
    /// An hourly rollup was completed
    Rollup1h(Rollup),
    /// A daily rollup was completed
    RollupDaily(Rollup),
}

/// In-memory accumulator for generating rollups from raw samples
///
/// This struct maintains rolling buffers of samples and generates higher-tier
/// rollups when accumulation thresholds are met. It publishes events to a
/// PubSubChannel for consumption by storage and UI tasks.
///
/// ## Accumulation Windows
///
/// - **5-minute rollups**: 30 raw samples (10s × 30 = 5 minutes)
/// - **Hourly rollups**: 12 five-minute rollups (5m × 12 = 1 hour)
/// - **Daily rollups**: 24 hourly rollups (1h × 24 = 24 hours)
///
/// ## Usage
///
/// ```rust,ignore
/// // Create a global pub-sub channel
/// static ROLLUP_CHANNEL: PubSubChannel<...> = PubSubChannel::new();
///
/// let publisher = ROLLUP_CHANNEL.publisher().unwrap();
/// let mut accumulator = RollupAccumulator::new(publisher);
///
/// // Add samples every 10 seconds
/// accumulator.add_sample(timestamp, &sensor_values).await;
/// ```
pub struct RollupAccumulator<'a> {
    /// Buffer for raw samples (up to 30 for 5-minute rollup)
    raw_buffer: Vec<RawSample>,
    /// Buffer for 5-minute rollups (up to 12 for hourly rollup)
    rollup_5m_buffer: Vec<Rollup>,
    /// Buffer for hourly rollups (up to 24 for daily rollup)
    rollup_1h_buffer: Vec<Rollup>,
    /// Publisher for sending rollup events
    publisher: Publisher<
        'a,
        CriticalSectionRawMutex,
        RollupEvent,
        EVENT_CHANNEL_CAPACITY,
        EVENT_SUBSCRIBERS,
        EVENT_PUBLISHERS,
    >,
}

impl<'a> RollupAccumulator<'a> {
    /// Create a new rollup accumulator with a publisher
    pub fn new(
        publisher: Publisher<
            'a,
            CriticalSectionRawMutex,
            RollupEvent,
            EVENT_CHANNEL_CAPACITY,
            EVENT_SUBSCRIBERS,
            EVENT_PUBLISHERS,
        >,
    ) -> Self {
        Self {
            raw_buffer: Vec::with_capacity(30),
            rollup_5m_buffer: Vec::with_capacity(12),
            rollup_1h_buffer: Vec::with_capacity(24),
            publisher,
        }
    }

    /// Drop every window still being filled, so the next rollup holds only
    /// samples added from now on. Used when the clock is set while samples
    /// are being counted from boot: no rollup may mix the two timescales.
    pub fn discard_partial_windows(&mut self) {
        self.raw_buffer.clear();
        self.rollup_5m_buffer.clear();
        self.rollup_1h_buffer.clear();
    }

    /// Add a new raw sample to the accumulator
    ///
    /// This should be called every 10 seconds with fresh sensor readings.
    /// When 30 samples accumulate, a 5-minute rollup is automatically generated.
    /// All events are published to subscribers (storage manager, UI tasks, etc.)
    ///
    /// Slots without a valid reading hold [`MISSING_READING`]; they are left
    /// out of every rollup, and a window with no valid reading for a sensor
    /// stores that sensor as missing.
    pub async fn add_sample(&mut self, timestamp: u32, values: &[i32; MAX_SENSORS]) {
        let sample = RawSample::new(timestamp, values);

        // Publish raw sample event
        self.publisher.publish(RollupEvent::RawSample(sample)).await;

        // Try to add to buffer; if full, generate rollup
        if self.raw_buffer.len() < 30 {
            self.raw_buffer.push(sample);
        } else {
            // Buffer is full (30 samples), generate 5-minute rollup
            self.generate_5m_rollup().await;
            // Clear buffer and add current sample
            self.raw_buffer.clear();
            self.raw_buffer.push(sample);
        }
    }

    /// Generate a 5-minute rollup from accumulated raw samples
    async fn generate_5m_rollup(&mut self) {
        let Some(rollup) = rollup_of_samples(&self.raw_buffer) else {
            return;
        };

        // Publish 5-minute rollup event
        self.publisher.publish(RollupEvent::Rollup5m(rollup)).await;

        // Add to hourly buffer
        if self.rollup_5m_buffer.len() < 12 {
            self.rollup_5m_buffer.push(rollup);
        } else {
            // Buffer is full (12 rollups), generate hourly rollup
            self.generate_1h_rollup().await;
            self.rollup_5m_buffer.clear();
            self.rollup_5m_buffer.push(rollup);
        }
    }

    /// Generate an hourly rollup from accumulated 5-minute rollups
    async fn generate_1h_rollup(&mut self) {
        let Some(rollup) = rollup_of_rollups(&self.rollup_5m_buffer) else {
            return;
        };

        // Publish hourly rollup event
        self.publisher.publish(RollupEvent::Rollup1h(rollup)).await;

        // Add to daily buffer
        if self.rollup_1h_buffer.len() < 24 {
            self.rollup_1h_buffer.push(rollup);
        } else {
            // Buffer is full (24 rollups), generate daily rollup
            self.generate_daily_rollup().await;
            self.rollup_1h_buffer.clear();
            self.rollup_1h_buffer.push(rollup);
        }
    }

    /// Generate a daily rollup from accumulated hourly rollups
    async fn generate_daily_rollup(&mut self) {
        let Some(rollup) = rollup_of_rollups(&self.rollup_1h_buffer) else {
            return;
        };

        // Publish daily rollup event
        self.publisher
            .publish(RollupEvent::RollupDaily(rollup))
            .await;
    }
}

/// Running avg/min/max of one sensor slot over a window, fed only with
/// valid readings.
#[derive(Clone, Copy)]
struct SlotAggregate {
    // Sum in i64: a single sensor value (e.g. pressure in milli-Pa ~1.0e8)
    // summed over up to 30 samples exceeds i32::MAX and would overflow.
    sum: i64,
    count: i64,
    min: i32,
    max: i32,
}

impl SlotAggregate {
    const EMPTY: Self = Self {
        sum: 0,
        count: 0,
        min: i32::MAX,
        max: i32::MIN,
    };

    /// Fold in one valid entry: a reading (`avg == min == max`) or a
    /// lower-tier rollup's aggregates.
    fn include(&mut self, avg: i32, min: i32, max: i32) {
        self.sum += i64::from(avg);
        self.count += 1;
        self.min = self.min.min(min);
        self.max = self.max.max(max);
    }

    /// `(avg, min, max)` for storage; all [`MISSING_READING`] when the window
    /// held no valid entry.
    fn finish(self) -> (i32, i32, i32) {
        if self.count == 0 {
            return (MISSING_READING, MISSING_READING, MISSING_READING);
        }
        ((self.sum / self.count) as i32, self.min, self.max)
    }
}

/// Build a rollup from aggregated slots, starting at `start_ts`.
fn rollup_from_aggregates(start_ts: u32, slots: &[SlotAggregate; MAX_SENSORS]) -> Rollup {
    let mut avg = [MISSING_READING; MAX_SENSORS];
    let mut min = [MISSING_READING; MAX_SENSORS];
    let mut max = [MISSING_READING; MAX_SENSORS];
    for (i, slot) in slots.iter().enumerate() {
        (avg[i], min[i], max[i]) = slot.finish();
    }
    Rollup::new(start_ts, &avg, &min, &max)
}

/// Aggregate raw samples into a rollup; missing readings are left out.
///
/// Returns `None` for an empty window.
fn rollup_of_samples(samples: &[RawSample]) -> Option<Rollup> {
    let start_ts = samples.first()?.timestamp;
    let mut slots = [SlotAggregate::EMPTY; MAX_SENSORS];
    for sample in samples {
        for (i, slot) in slots.iter_mut().enumerate() {
            if let Some(value) = sample.value(i) {
                slot.include(value, value, value);
            }
        }
    }
    Some(rollup_from_aggregates(start_ts, &slots))
}

/// Aggregate lower-tier rollups into one; rollups in which a sensor is
/// missing are left out of that sensor's aggregates.
///
/// Returns `None` for an empty window.
fn rollup_of_rollups(rollups: &[Rollup]) -> Option<Rollup> {
    let start_ts = rollups.first()?.start_ts;
    let mut slots = [SlotAggregate::EMPTY; MAX_SENSORS];
    for rollup in rollups {
        for (i, slot) in slots.iter_mut().enumerate() {
            if let (Some(avg), Some(min), Some(max)) = (
                rollup.avg_value(i),
                rollup.min_value(i),
                rollup.max_value(i),
            ) {
                slot.include(avg, min, max);
            }
        }
    }
    Some(rollup_from_aggregates(start_ts, &slots))
}

#[cfg(test)]
mod tests {
    use super::super::encode_reading;
    use super::*;
    use crate::sensors::{CO2, PRESSURE, TEMPERATURE};

    fn sample(timestamp: u32, temperature: Option<i32>, co2: Option<i32>) -> RawSample {
        let mut values = [MISSING_READING; MAX_SENSORS];
        values[TEMPERATURE] = encode_reading(temperature);
        values[CO2] = encode_reading(co2);
        RawSample::new(timestamp, &values)
    }

    #[test]
    fn missing_samples_are_left_out_of_avg_min_max() {
        let samples = [
            sample(100, Some(20_000), Some(400_000)),
            sample(110, None, Some(600_000)),
            sample(120, Some(22_000), None),
        ];
        let rollup = rollup_of_samples(&samples).expect("window is not empty");

        assert_eq!(rollup.start_ts, 100);
        // A missing reading is not a zero: the average stays between readings.
        assert_eq!(rollup.avg_value(TEMPERATURE), Some(21_000));
        assert_eq!(rollup.min_value(TEMPERATURE), Some(20_000));
        assert_eq!(rollup.max_value(TEMPERATURE), Some(22_000));
        assert_eq!(rollup.avg_value(CO2), Some(500_000));
        assert_eq!(rollup.min_value(CO2), Some(400_000));
    }

    #[test]
    fn a_window_without_valid_samples_is_missing() {
        let samples = [sample(100, None, Some(400_000)), sample(110, None, None)];
        let rollup = rollup_of_samples(&samples).expect("window is not empty");

        assert_eq!(rollup.avg_value(TEMPERATURE), None);
        assert_eq!(rollup.min_value(TEMPERATURE), None);
        assert_eq!(rollup.max_value(TEMPERATURE), None);
        // Slots no sensor fills are missing too.
        assert_eq!(rollup.avg_value(PRESSURE), None);
    }

    #[test]
    fn higher_tiers_skip_rollups_missing_a_sensor() {
        let first = rollup_of_samples(&[sample(0, Some(20_000), None)]);
        let second = rollup_of_samples(&[sample(300, None, None)]);
        let third = rollup_of_samples(&[sample(600, Some(24_000), Some(500_000))]);
        let rollups: alloc::vec::Vec<Rollup> =
            [first, second, third].into_iter().flatten().collect();
        let hourly = rollup_of_rollups(&rollups).expect("window is not empty");

        assert_eq!(hourly.start_ts, 0);
        assert_eq!(hourly.avg_value(TEMPERATURE), Some(22_000));
        assert_eq!(hourly.min_value(TEMPERATURE), Some(20_000));
        assert_eq!(hourly.max_value(TEMPERATURE), Some(24_000));
        assert_eq!(hourly.avg_value(CO2), Some(500_000));
        assert_eq!(hourly.avg_value(PRESSURE), None);
    }

    #[test]
    fn empty_windows_produce_no_rollup() {
        assert!(rollup_of_samples(&[]).is_none());
        assert!(rollup_of_rollups(&[]).is_none());
    }
}
