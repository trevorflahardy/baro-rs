//! Data buffer management for trend data

use heapless::{Deque, Vec};

use crate::sensors::SensorType;
use crate::storage::{RawSample, Rollup};

use super::constants::{DataPoint, MAX_DATA_POINTS};
use super::stats::TrendStats;

/// Ring buffer for storing time-series data points
pub(super) struct TrendDataBuffer {
    /// Ring buffer of (timestamp, value) pairs using Deque
    pub(super) points: Deque<DataPoint, MAX_DATA_POINTS>,
    /// Index of the sensor in the MAX_SENSORS array
    sensor_index: usize,
}

impl TrendDataBuffer {
    /// Create a new data buffer for a specific sensor
    pub(super) fn new(sensor_type: SensorType) -> Self {
        Self {
            points: Deque::new(),
            sensor_index: sensor_type.index(),
        }
    }

    /// Add a data point from a raw sample; a missing reading is kept as a gap
    pub(super) fn push_from_raw_sample(&mut self, sample: &RawSample) {
        self.push((sample.timestamp, sample.value(self.sensor_index)));
    }

    /// Add a data point from a rollup (using average); a window without a
    /// reading is kept as a gap
    pub(super) fn push_from_rollup(&mut self, rollup: &Rollup) {
        self.push((rollup.start_ts, rollup.avg_value(self.sensor_index)));
    }

    fn push(&mut self, point: DataPoint) {
        // If buffer is full, remove oldest
        if self.points.is_full() {
            self.points.pop_front();
        }
        let _ = self.points.push_back(point);
    }

    /// The most recent sample's value; `None` when the buffer is empty or the
    /// latest sample is missing
    pub(super) fn latest_value(&self) -> Option<i32> {
        self.points.back().and_then(|(_, value)| *value)
    }

    /// Number of points that hold a value (gaps excluded)
    pub(super) fn value_count(&self) -> usize {
        self.points
            .iter()
            .filter(|(_, value)| value.is_some())
            .count()
    }

    /// Bulk load multiple rollups into the buffer (for initialization)
    /// This is more efficient than calling push_from_rollup repeatedly
    pub(super) fn load_rollups(&mut self, rollups: &[Rollup]) {
        for rollup in rollups {
            self.push_from_rollup(rollup);
        }
    }

    /// Bulk load multiple raw samples into the buffer (for initialization)
    /// This is more efficient than calling push_from_raw_sample repeatedly
    pub(super) fn load_raw_samples(&mut self, samples: &[RawSample]) {
        for sample in samples {
            self.push_from_raw_sample(sample);
        }
    }

    /// Get the oldest timestamp in the buffer
    pub(super) fn oldest_timestamp(&self) -> Option<u32> {
        self.points.front().map(|(ts, _)| *ts)
    }

    /// Get data points within the specified time window (seconds)
    pub(super) fn get_window_data(
        &self,
        window_secs: u32,
        now: u32,
    ) -> Vec<DataPoint, MAX_DATA_POINTS> {
        let window_start = now.saturating_sub(window_secs);

        self.points
            .iter()
            .filter(|(ts, _)| *ts >= window_start)
            .copied()
            .collect()
    }

    /// Calculate statistics for the current time window (seconds); missing
    /// samples are left out
    pub(super) fn calculate_stats(&self, window_secs: u32, now: u32) -> TrendStats {
        let data = self.get_window_data(window_secs, now);

        let mut sum = 0i64;
        let mut min = i32::MAX;
        let mut max = i32::MIN;
        let mut count = 0usize;

        for value in data.iter().filter_map(|(_, value)| *value) {
            sum += i64::from(value);
            min = min.min(value);
            max = max.max(value);
            count += 1;
        }

        if count == 0 {
            return TrendStats::default();
        }

        TrendStats {
            avg: (sum / count as i64) as i32,
            min,
            max,
            count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{MAX_SENSORS, MISSING_READING};

    fn sample(timestamp: u32, co2: Option<i32>) -> RawSample {
        let mut values = [MISSING_READING; MAX_SENSORS];
        if let Some(co2) = co2 {
            values[SensorType::Co2.index()] = co2;
        }
        RawSample::new(timestamp, &values)
    }

    #[test]
    fn missing_samples_are_gaps_left_out_of_stats() {
        let mut buffer = TrendDataBuffer::new(SensorType::Co2);
        buffer.load_raw_samples(&[
            sample(100, Some(400_000)),
            sample(110, None),
            sample(120, Some(600_000)),
        ]);

        assert_eq!(buffer.points.len(), 3);
        assert_eq!(buffer.value_count(), 2);
        let stats = buffer.calculate_stats(60, 120);
        assert_eq!(stats.count, 2);
        assert_eq!(stats.avg, 500_000);
        assert_eq!(stats.min, 400_000);
        assert_eq!(stats.max, 600_000);
    }

    #[test]
    fn a_window_of_missing_samples_has_no_stats_and_no_latest_value() {
        let mut buffer = TrendDataBuffer::new(SensorType::Co2);
        buffer.load_raw_samples(&[sample(100, None), sample(110, None)]);

        assert_eq!(buffer.calculate_stats(60, 110).count, 0);
        assert_eq!(buffer.latest_value(), None);

        buffer.push_from_raw_sample(&sample(120, Some(500_000)));
        assert_eq!(buffer.latest_value(), Some(500_000));
    }

    #[test]
    fn the_latest_value_is_missing_when_the_newest_sample_is() {
        let mut buffer = TrendDataBuffer::new(SensorType::Co2);
        buffer.load_raw_samples(&[sample(100, Some(400_000)), sample(110, Some(450_000))]);
        buffer.push_from_raw_sample(&sample(120, None));

        assert_eq!(buffer.latest_value(), None);
        assert_eq!(buffer.calculate_stats(60, 120).count, 2);
    }
}
