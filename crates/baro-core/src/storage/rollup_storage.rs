use super::{MAX_SENSORS, decode_reading};
use crate::sensors::{CO2, HUMIDITY, TEMPERATURE};
use crate::ui::reading::MISSING_READING_TEXT;
use core::fmt::Display;

/// On-disk size of a [`RawSample`] record, in bytes.
pub const RAW_SAMPLE_RECORD_BYTES: usize = 96;

/// On-disk size of a [`Rollup`] record, in bytes.
pub const ROLLUP_RECORD_BYTES: usize = 256;

// The SD card format depends on these sizes; a field change must not move them.
const _: () = assert!(core::mem::size_of::<RawSample>() == RAW_SAMPLE_RECORD_BYTES);
const _: () = assert!(core::mem::size_of::<Rollup>() == ROLLUP_RECORD_BYTES);

/// Fixed-point steps per unit in the debug output below (thousandths).
const DEBUG_MILLI_UNITS_PER_UNIT: f32 = 1000.0;

/// A stored slot formatted for debug logs: the value in whole units, or `--`.
struct DebugReading(i32);

impl Display for DebugReading {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match decode_reading(self.0) {
            Some(value) => write!(f, "{:.2}", value as f32 / DEBUG_MILLI_UNITS_PER_UNIT),
            None => f.write_str(MISSING_READING_TEXT),
        }
    }
}

/// Raw sensor sample, recorded every 10 seconds
///
/// This is the highest-resolution data tier, retained for 24 hours only.
/// Raw samples are stored in a ring buffer that overwrites itself daily.
///
/// Binary size: 96 bytes (padded for alignment)
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RawSample {
    /// Timestamp in seconds since epoch (or boot time)
    pub timestamp: u32,
    /// Sensor readings in fixed-point format (e.g., milli-units)
    ///
    /// Each sensor value is stored as a signed 32-bit integer. For example:
    /// - Temperature: 25.3°C → 25300 (milli-degrees)
    /// - Humidity: 45.2% → 45200 (milli-percent)
    /// - CO2: 415 ppm → 415000 (milli-ppm)
    ///
    /// A slot with no valid reading holds [`super::MISSING_READING`]; read
    /// slots through [`RawSample::value`].
    pub values: [i32; MAX_SENSORS],
    /// Padding to reach 96 bytes for efficient SD card I/O
    _padding: [u8; 12],
}

impl Display for RawSample {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "[RawSample] timestamp: {}, temperature: {}°C, humidity: {}%, co2: {} ppm",
            self.timestamp,
            DebugReading(self.values[TEMPERATURE]),
            DebugReading(self.values[HUMIDITY]),
            DebugReading(self.values[CO2])
        )
    }
}

impl RawSample {
    fn as_slice(&self) -> &[u8] {
        // Safety: RawSample is #[repr(C)] and contains only plain data types
        unsafe {
            core::slice::from_raw_parts(
                (self as *const RawSample) as *const u8,
                core::mem::size_of::<RawSample>(),
            )
        }
    }
}

impl AsRef<[u8]> for RawSample {
    fn as_ref(&self) -> &[u8] {
        self.as_slice()
    }
}

impl AsMut<[u8]> for RawSample {
    fn as_mut(&mut self) -> &mut [u8] {
        // Safety: RawSample is #[repr(C)] and contains only plain data types
        unsafe {
            core::slice::from_raw_parts_mut(
                (self as *mut RawSample) as *mut u8,
                core::mem::size_of::<RawSample>(),
            )
        }
    }
}

/// Aggregated rollup record containing average, minimum, and maximum values
///
/// Used for 5-minute, hourly, and daily rollups. Each rollup summarizes
/// multiple lower-tier records into statistical aggregates.
///
/// Binary size: 256 bytes (padded for alignment)
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Rollup {
    /// Start timestamp of the aggregation window (seconds since epoch)
    pub start_ts: u32,
    /// Average value for each sensor over the window
    ///
    /// A sensor with no valid reading in the window holds
    /// [`super::MISSING_READING`] in `avg`, `min` and `max`; read them through
    /// [`Rollup::avg_value`], [`Rollup::min_value`] and [`Rollup::max_value`].
    pub avg: [i32; MAX_SENSORS],
    /// Minimum value for each sensor over the window
    pub min: [i32; MAX_SENSORS],
    /// Maximum value for each sensor over the window
    pub max: [i32; MAX_SENSORS],
    /// Padding to reach 256 bytes for efficient SD card I/O
    _padding: [u8; 12],
}

impl Display for Rollup {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        // Only displaying averages here as others aren't vital for debugging.
        write!(
            f,
            "[Rollup] start_ts: {}, avg: {}°C, {}%, {} ppm",
            self.start_ts,
            DebugReading(self.avg[TEMPERATURE]),
            DebugReading(self.avg[HUMIDITY]),
            DebugReading(self.avg[CO2])
        )
    }
}

impl AsMut<[u8]> for Rollup {
    fn as_mut(&mut self) -> &mut [u8] {
        // Safety: Rollup is #[repr(C)] and contains only plain data types
        unsafe {
            core::slice::from_raw_parts_mut(
                (self as *mut Rollup) as *mut u8,
                core::mem::size_of::<Rollup>(),
            )
        }
    }
}

/// Lifetime statistics tracking cumulative metrics across all time
///
/// This single record is periodically overwritten to track long-term trends,
/// extrema, and cumulative exposure metrics.
///
/// Binary size: 256 bytes (padded for alignment)
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct LifetimeStats {
    /// Timestamp when the device first booted (seconds since epoch)
    pub boot_time: u32,
    /// Total number of samples recorded since boot
    pub total_samples: u64,
    /// Cumulative integral of each sensor value (for exposure metrics)
    ///
    /// Example: Total degree-hours, total humidity exposure, etc.
    pub sensor_integrals: [i64; MAX_SENSORS],
    /// Maximum value ever recorded for each sensor
    pub sensor_max: [i32; MAX_SENSORS],
    /// Minimum value ever recorded for each sensor
    pub sensor_min: [i32; MAX_SENSORS],
    /// Padding to reach 256 bytes for efficient SD card I/O
    _padding: [u8; 24],
}

impl Display for LifetimeStats {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let temp_max = self.sensor_max[TEMPERATURE] as f32 / 1000.0;
        let temp_min = self.sensor_min[TEMPERATURE] as f32 / 1000.0;
        let humidity_max = self.sensor_max[HUMIDITY] as f32 / 1000.0;
        let humidity_min = self.sensor_min[HUMIDITY] as f32 / 1000.0;
        let co2_max = self.sensor_max[CO2] as f32 / 1000.0;
        let co2_min = self.sensor_min[CO2] as f32 / 1000.0;

        write!(
            f,
            "[LifetimeStats] boot_time: {}, total_samples: {}, temp_max: {:.2}°C, temp_min: {:.2}°C, humidity_max: {:.2}%, humidity_min: {:.2}%, co2_max: {:.2} ppm, co2_min: {:.2} ppm",
            self.boot_time,
            self.total_samples,
            temp_max,
            temp_min,
            humidity_max,
            humidity_min,
            co2_max,
            co2_min
        )
    }
}

impl RawSample {
    /// Create a new raw sample with the given timestamp and sensor values
    pub fn new(timestamp: u32, values: &[i32; MAX_SENSORS]) -> Self {
        Self {
            timestamp,
            values: *values,
            _padding: [0; 12],
        }
    }

    /// Reading in slot `index`, or `None` when the sensor delivered none.
    pub fn value(&self, index: usize) -> Option<i32> {
        self.values.get(index).copied().and_then(decode_reading)
    }
}

impl Rollup {
    /// Create a new rollup record with the given timestamp and aggregates
    pub fn new(
        start_ts: u32,
        avg: &[i32; MAX_SENSORS],
        min: &[i32; MAX_SENSORS],
        max: &[i32; MAX_SENSORS],
    ) -> Self {
        Self {
            start_ts,
            avg: *avg,
            min: *min,
            max: *max,
            _padding: [0; 12],
        }
    }

    /// Window average for slot `index`, or `None` when the sensor delivered
    /// no reading in the window.
    pub fn avg_value(&self, index: usize) -> Option<i32> {
        self.avg.get(index).copied().and_then(decode_reading)
    }

    /// Window minimum for slot `index`; `None` exactly when `avg_value` is.
    pub fn min_value(&self, index: usize) -> Option<i32> {
        self.min.get(index).copied().and_then(decode_reading)
    }

    /// Window maximum for slot `index`; `None` exactly when `avg_value` is.
    pub fn max_value(&self, index: usize) -> Option<i32> {
        self.max.get(index).copied().and_then(decode_reading)
    }

    pub fn as_slice(&self) -> &[u8] {
        // Safety: Rollup is #[repr(C)] and contains only plain data types
        unsafe {
            core::slice::from_raw_parts(
                (self as *const Rollup) as *const u8,
                core::mem::size_of::<Rollup>(),
            )
        }
    }
}

impl AsRef<[u8]> for Rollup {
    fn as_ref(&self) -> &[u8] {
        self.as_slice()
    }
}

impl LifetimeStats {
    /// Create a new lifetime stats record
    pub fn new(boot_time: u32) -> Self {
        Self {
            boot_time,
            total_samples: 0,
            sensor_integrals: [0; MAX_SENSORS],
            sensor_max: [i32::MIN; MAX_SENSORS],
            sensor_min: [i32::MAX; MAX_SENSORS],
            _padding: [0; 24],
        }
    }

    /// The record saved on the card, or a new one starting at `boot_time` when
    /// the card holds no whole record (a new card).
    ///
    /// A new record must not start from zeros: a zero minimum or maximum would
    /// stay the extreme ever seen for every sensor whose readings never cross
    /// zero (CO2, humidity, pressure, an indoor temperature).
    pub fn from_saved(saved: &[u8], boot_time: u32) -> Self {
        if saved.len() < core::mem::size_of::<Self>() {
            return Self::new(boot_time);
        }
        Self::from(saved)
    }

    /// Update lifetime statistics with a new sample
    ///
    /// Slots without a valid reading leave their integral and extrema as
    /// they are.
    pub fn update(&mut self, sample: &RawSample) {
        self.total_samples += 1;

        for i in 0..MAX_SENSORS {
            let Some(value) = sample.value(i) else {
                continue;
            };
            // Update integrals (for exposure metrics)
            self.sensor_integrals[i] = self.sensor_integrals[i].saturating_add(i64::from(value));

            // Update extrema
            self.sensor_max[i] = self.sensor_max[i].max(value);
            self.sensor_min[i] = self.sensor_min[i].min(value);
        }
    }

    fn as_slice(&self) -> &[u8] {
        // Safety: LifetimeStats is #[repr(C)] and contains only plain data types
        unsafe {
            core::slice::from_raw_parts(
                (self as *const LifetimeStats) as *const u8,
                core::mem::size_of::<LifetimeStats>(),
            )
        }
    }
}

impl AsMut<[u8]> for LifetimeStats {
    fn as_mut(&mut self) -> &mut [u8] {
        // Safety: LifetimeStats is #[repr(C)] and contains only plain data types
        unsafe {
            core::slice::from_raw_parts_mut(
                (self as *mut LifetimeStats) as *mut u8,
                core::mem::size_of::<LifetimeStats>(),
            )
        }
    }
}

impl AsRef<[u8]> for LifetimeStats {
    fn as_ref(&self) -> &[u8] {
        self.as_slice()
    }
}

impl From<&[u8]> for LifetimeStats {
    fn from(bytes: &[u8]) -> Self {
        // Safety: We copy only up to the size of LifetimeStats
        let mut stats = LifetimeStats::default();
        let len = core::mem::size_of::<LifetimeStats>().min(bytes.len());
        stats.as_mut()[..len].copy_from_slice(&bytes[..len]);
        stats
    }
}

impl<const N: usize> From<&mut [u8; N]> for LifetimeStats {
    fn from(bytes: &mut [u8; N]) -> Self {
        // Verify that N is at least the size of LifetimeStats
        assert!(N >= core::mem::size_of::<LifetimeStats>());

        // Safety: We copy only up to the size of LifetimeStats
        let mut stats = LifetimeStats::default();
        let len = core::mem::size_of::<LifetimeStats>().min(bytes.len());
        stats.as_mut()[..len].copy_from_slice(&bytes[..len]);
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::super::MISSING_READING;
    use super::*;

    /// Byte offset of `avg` in a rollup record: right after `start_ts`.
    const ROLLUP_AVG_OFFSET_BYTES: usize = core::mem::size_of::<u32>();

    /// Size of one stored slot.
    const SLOT_BYTES: usize = core::mem::size_of::<i32>();

    fn rollup_with_temperature(avg: i32) -> Rollup {
        let mut values = [MISSING_READING; MAX_SENSORS];
        values[TEMPERATURE] = avg;
        Rollup::new(1_000, &values, &values, &values)
    }

    /// Reload a rollup from its on-disk bytes, as `SdCardManager` does.
    fn reload(bytes: &[u8]) -> Rollup {
        let mut reloaded = Rollup::default();
        reloaded.as_mut().copy_from_slice(bytes);
        reloaded
    }

    #[test]
    fn missing_slots_survive_a_disk_round_trip() {
        let rollup = rollup_with_temperature(21_500);
        let reloaded = reload(rollup.as_ref());

        assert_eq!(reloaded.start_ts, 1_000);
        assert_eq!(reloaded.avg_value(TEMPERATURE), Some(21_500));
        assert_eq!(reloaded.avg_value(HUMIDITY), None);
        assert_eq!(reloaded.min_value(CO2), None);
        assert_eq!(reloaded.max_value(CO2), None);
    }

    #[test]
    fn existing_records_read_every_slot_as_a_value() {
        // Records on existing cards hold a reading in every slot, zeros
        // included; they read back unchanged.
        let mut bytes = [0_u8; ROLLUP_RECORD_BYTES];
        let co2_offset = ROLLUP_AVG_OFFSET_BYTES + CO2 * SLOT_BYTES;
        bytes[co2_offset..co2_offset + SLOT_BYTES].copy_from_slice(&415_000_i32.to_le_bytes());
        let reloaded = reload(&bytes);

        assert_eq!(reloaded.avg_value(CO2), Some(415_000));
        assert_eq!(reloaded.avg_value(TEMPERATURE), Some(0));
        assert_eq!(reloaded.min_value(TEMPERATURE), Some(0));
    }

    #[test]
    fn missing_marker_is_stored_little_endian_in_place() {
        let rollup = rollup_with_temperature(0);
        let humidity_offset = ROLLUP_AVG_OFFSET_BYTES + HUMIDITY * SLOT_BYTES;
        assert_eq!(
            rollup.as_ref()[humidity_offset..humidity_offset + SLOT_BYTES],
            MISSING_READING.to_le_bytes()
        );
    }

    #[test]
    fn out_of_range_slots_read_as_missing() {
        let sample = RawSample::new(0, &[0; MAX_SENSORS]);
        assert_eq!(sample.value(MAX_SENSORS), None);
    }

    #[test]
    fn lifetime_stats_skip_missing_slots() {
        let mut values = [MISSING_READING; MAX_SENSORS];
        values[TEMPERATURE] = 20_000;
        let mut stats = LifetimeStats::new(0);
        stats.update(&RawSample::new(10, &values));

        assert_eq!(stats.total_samples, 1);
        assert_eq!(stats.sensor_integrals[TEMPERATURE], 20_000);
        assert_eq!(stats.sensor_max[TEMPERATURE], 20_000);
        assert_eq!(stats.sensor_integrals[CO2], 0);
        assert_eq!(stats.sensor_min[CO2], i32::MAX);
    }

    fn sample_with_co2(timestamp: u32, co2: i32) -> RawSample {
        let mut values = [MISSING_READING; MAX_SENSORS];
        values[CO2] = co2;
        RawSample::new(timestamp, &values)
    }

    #[test]
    fn lifetime_stats_on_a_new_card_start_without_extremes() {
        let mut stats = LifetimeStats::from_saved(&[], 1_000);
        stats.update(&sample_with_co2(1_010, 415_000));

        assert_eq!(stats.sensor_min[CO2], 415_000);
        assert_eq!(stats.sensor_max[CO2], 415_000);
        assert_eq!(stats.boot_time, 1_000);
    }

    #[test]
    fn lifetime_stats_saved_on_the_card_load_as_they_were() {
        let mut saved = LifetimeStats::new(500);
        saved.update(&sample_with_co2(510, 415_000));
        saved.update(&sample_with_co2(520, 600_000));

        let stats = LifetimeStats::from_saved(saved.as_ref(), 1_000);
        assert_eq!(stats.boot_time, 500);
        assert_eq!(stats.total_samples, 2);
        assert_eq!(stats.sensor_min[CO2], 415_000);
        assert_eq!(stats.sensor_max[CO2], 600_000);
    }
}
