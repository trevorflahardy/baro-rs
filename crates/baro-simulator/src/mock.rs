//! Synthetic sensor data so pages can be exercised without hardware.
//!
//! Every reading is a deterministic function of the Unix timestamp, so the
//! history loaded into trend pages and the live samples join up seamlessly,
//! and headless screenshots are reproducible when started from a fixed epoch.

use baro_core::power::BatteryStatus;
use baro_core::sensors::{CO2, HUMIDITY, LUX, PRESSURE, TEMPERATURE};
use baro_core::storage::RawSample;
use baro_core::ui::SensorData;

/// Fixed-point scale of `RawSample` values: thousandths of the display unit.
const MILLI_UNITS_PER_UNIT: f64 = 1_000.0;

/// `RawSample` stores pressure in milli-pascals: 100 Pa/hPa x 1000 mPa/Pa.
const MILLIPASCALS_PER_HPA: f64 = 100_000.0;

/// Cell voltage of the mock battery; about 82 % on the LiPo curve.
const MOCK_BATTERY_CELL_MILLIVOLTS: u16 = 3_997;

/// A slow sine plus a faster ripple, so values move like real air does.
struct Wave {
    base: f64,
    amplitude: f64,
    period_secs: f64,
    ripple_amplitude: f64,
    ripple_period_secs: f64,
}

impl Wave {
    fn at(&self, t_secs: f64) -> f64 {
        self.base
            + self.amplitude * (t_secs / self.period_secs).sin()
            + self.ripple_amplitude * (t_secs / self.ripple_period_secs).cos()
    }
}

/// Temperature: 20-26 °C.
const TEMPERATURE_C: Wave = Wave {
    base: 23.0,
    amplitude: 3.0,
    period_secs: 120.0,
    ripple_amplitude: 0.5,
    ripple_period_secs: 37.0,
};

/// Relative humidity: 40-60 %.
const HUMIDITY_PERCENT: Wave = Wave {
    base: 50.0,
    amplitude: 10.0,
    period_secs: 180.0,
    ripple_amplitude: 2.0,
    ripple_period_secs: 23.0,
};

/// CO2: 400-800 ppm.
const CO2_PPM: Wave = Wave {
    base: 600.0,
    amplitude: 200.0,
    period_secs: 300.0,
    ripple_amplitude: 30.0,
    ripple_period_secs: 41.0,
};

/// Illuminance: 200-600 lux.
const ILLUMINANCE_LUX: Wave = Wave {
    base: 400.0,
    amplitude: 200.0,
    period_secs: 240.0,
    ripple_amplitude: 50.0,
    ripple_period_secs: 31.0,
};

/// Barometric pressure: 1006-1020 hPa.
const PRESSURE_HPA: Wave = Wave {
    base: 1013.25,
    amplitude: 5.0,
    period_secs: 600.0,
    ripple_amplitude: 2.0,
    ripple_period_secs: 97.0,
};

/// Readings for one instant, in display units.
struct Readings {
    temperature_c: f64,
    humidity_percent: f64,
    co2_ppm: f64,
    lux: f64,
    pressure_hpa: f64,
}

impl Readings {
    fn at(timestamp_secs: u64) -> Self {
        let t = timestamp_secs as f64;
        Self {
            temperature_c: TEMPERATURE_C.at(t),
            humidity_percent: HUMIDITY_PERCENT.at(t),
            co2_ppm: CO2_PPM.at(t),
            lux: ILLUMINANCE_LUX.at(t),
            pressure_hpa: PRESSURE_HPA.at(t),
        }
    }
}

/// Generates synthetic sensor readings along a simulated clock.
pub struct MockSensorGenerator {
    now_secs: u64,
}

impl MockSensorGenerator {
    /// Start the simulated clock at `start_epoch_secs` (Unix time).
    pub fn new(start_epoch_secs: u64) -> Self {
        Self {
            now_secs: start_epoch_secs,
        }
    }

    /// Current simulated Unix time.
    pub fn now_secs(&self) -> u64 {
        self.now_secs
    }

    /// Advance the clock by `step_secs` and return the reading at the new time.
    pub fn next_sample(&mut self, step_secs: u64) -> SensorData {
        self.now_secs += step_secs;
        let readings = Readings::at(self.now_secs);
        SensorData {
            temperature: Some(readings.temperature_c as f32),
            humidity: Some(readings.humidity_percent as f32),
            co2: Some(readings.co2_ppm as f32),
            lux: Some(readings.lux as f32),
            pressure: Some(readings.pressure_hpa as f32),
            timestamp: self.now_secs,
        }
    }

    /// `count` raw samples spaced `interval_secs` apart, ending now.
    pub fn history(&self, count: u32, interval_secs: u32) -> Vec<RawSample> {
        let now = self.now_secs as u32;
        let start = now.saturating_sub(count.saturating_mul(interval_secs));
        (0..count)
            .map(|i| raw_sample_at(start + i * interval_secs))
            .collect()
    }
}

fn raw_sample_at(timestamp: u32) -> RawSample {
    let readings = Readings::at(u64::from(timestamp));
    let milli = |value: f64| (value * MILLI_UNITS_PER_UNIT) as i32;

    let mut sample = RawSample::default();
    sample.timestamp = timestamp;
    sample.values[TEMPERATURE] = milli(readings.temperature_c);
    sample.values[HUMIDITY] = milli(readings.humidity_percent);
    sample.values[CO2] = milli(readings.co2_ppm);
    sample.values[LUX] = milli(readings.lux);
    sample.values[PRESSURE] = (readings.pressure_hpa * MILLIPASCALS_PER_HPA) as i32;
    sample
}

/// Battery state reported to pages by the simulator.
pub fn mock_battery() -> Option<BatteryStatus> {
    BatteryStatus::from_cell_millivolts(MOCK_BATTERY_CELL_MILLIVOLTS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_battery_reads_about_82_percent() {
        let battery = mock_battery().expect("mock voltage is a plausible cell");
        assert_eq!(battery.percent, 82);
    }

    #[test]
    fn history_ends_at_the_current_time() {
        let generator = MockSensorGenerator::new(10_000);
        let history = generator.history(10, 10);
        assert_eq!(history.len(), 10);
        assert_eq!(history[0].timestamp, 9_900);
        assert_eq!(history[9].timestamp, 9_990);
    }
}
