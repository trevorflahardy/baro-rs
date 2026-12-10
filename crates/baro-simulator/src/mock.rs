//! Synthetic sensor data so pages can be exercised without hardware.
//!
//! Every reading is a deterministic function of the Unix timestamp, so the
//! history loaded into trend pages and the live samples join up seamlessly,
//! and headless screenshots are reproducible when started from a fixed epoch.

use baro_core::diagnostics::{
    DeviceStatus, FrameReport, FrameSample, FrameSummary, HeapUsage, I2cDevicePresence,
    MotionReading, PanicMessage, ResetCause, SdCardState, SensorCount, TimeFix, TimeSource,
    WifiLink,
};
use baro_core::display_profile::DisplayProfile;
use baro_core::power::BatteryStatus;
use baro_core::sensors::{CO2, HUMIDITY, LUX, PRESSURE, SensorType, TEMPERATURE};
use baro_core::storage::{MAX_SENSORS, MISSING_READING, RawSample};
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

/// Sensors the mock reports as missing, to exercise the missing-reading path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SensorFaults {
    /// Never deliver a reading.
    pub missing: Vec<SensorType>,
    /// Drop out for [`INTERMITTENT_OUTAGE_SECS`] of every
    /// [`INTERMITTENT_PERIOD_SECS`], then recover.
    pub intermittent: Vec<SensorType>,
}

/// Cycle length of an intermittent sensor's outages.
pub const INTERMITTENT_PERIOD_SECS: u32 = 300;

/// How long an intermittent sensor is missing in each cycle (the end of it).
pub const INTERMITTENT_OUTAGE_SECS: u32 = 60;

impl SensorFaults {
    /// Whether `sensor` delivers no reading at `timestamp`.
    pub fn is_missing(&self, sensor: SensorType, timestamp: u32) -> bool {
        let in_outage = timestamp % INTERMITTENT_PERIOD_SECS
            >= INTERMITTENT_PERIOD_SECS - INTERMITTENT_OUTAGE_SECS;
        self.missing.contains(&sensor) || (in_outage && self.intermittent.contains(&sensor))
    }
}

/// Generates synthetic sensor readings along a simulated clock.
pub struct MockSensorGenerator {
    now_secs: u64,
    faults: SensorFaults,
}

impl MockSensorGenerator {
    /// Start the simulated clock at `start_epoch_secs` (Unix time), with the
    /// sensors in `faults` reporting no reading.
    pub fn new(start_epoch_secs: u64, faults: SensorFaults) -> Self {
        Self {
            now_secs: start_epoch_secs,
            faults,
        }
    }

    /// Current simulated Unix time.
    pub fn now_secs(&self) -> u64 {
        self.now_secs
    }

    /// Advance the clock by `step_secs` and return the reading at the new time.
    ///
    /// Converted from the raw sample the firmware would record, the same way
    /// the firmware's display manager converts it.
    pub fn next_sample(&mut self, step_secs: u64) -> SensorData {
        self.now_secs += step_secs;
        SensorData::from_raw_sample(&self.raw_sample_at(self.now_secs as u32))
    }

    /// `count` raw samples spaced `interval_secs` apart, ending now.
    pub fn history(&self, count: u32, interval_secs: u32) -> Vec<RawSample> {
        let now = self.now_secs as u32;
        let start = now.saturating_sub(count.saturating_mul(interval_secs));
        (0..count)
            .map(|i| self.raw_sample_at(start + i * interval_secs))
            .collect()
    }

    fn raw_sample_at(&self, timestamp: u32) -> RawSample {
        let readings = Readings::at(u64::from(timestamp));
        let milli = |value: f64| (value * MILLI_UNITS_PER_UNIT) as i32;

        let mut values = [MISSING_READING; MAX_SENSORS];
        values[TEMPERATURE] = milli(readings.temperature_c);
        values[HUMIDITY] = milli(readings.humidity_percent);
        values[CO2] = milli(readings.co2_ppm);
        values[LUX] = milli(readings.lux);
        values[PRESSURE] = (readings.pressure_hpa * MILLIPASCALS_PER_HPA) as i32;
        for sensor in SensorType::ALL {
            if self.faults.is_missing(*sensor, timestamp) {
                values[sensor.index()] = MISSING_READING;
            }
        }
        RawSample::new(timestamp, &values)
    }
}

/// Battery state reported to pages by the simulator.
pub fn mock_battery() -> Option<BatteryStatus> {
    BatteryStatus::from_cell_millivolts(MOCK_BATTERY_CELL_MILLIVOLTS)
}

/// Version the mock device reports: the simulator's own.
const MOCK_FIRMWARE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Capacity of the mock SD card: a "32 GB" card as it formats.
const MOCK_SD_CARD_BYTES: u64 = 31_914_983_424;

const MOCK_IPV4: [u8; 4] = [192, 168, 1, 42];

const MOCK_HEAP: HeapUsage = HeapUsage {
    used_bytes: 1_012_480,
    free_bytes: 7_450_112,
    internal_free_bytes: 23_552,
};

/// Timing of a full-panel frame on the mock device.
/// A device lying face up and still: gravity on Z, and the zero error an
/// uncalibrated gyroscope shows at rest.
const MOCK_MOTION: MotionReading = MotionReading {
    acceleration_g: [0.02, -0.04, 0.99],
    angular_rate_dps: [5.6, -6.1, 0.4],
};
const MOCK_DRAW_MICROS: u32 = 21_400;
const MOCK_FLUSH_MICROS: u32 = 38_200;
const MOCK_INTERVAL_FRAMES: u32 = 12;
const MOCK_DRAW_MAX_MILLIS: u32 = 34;
const MOCK_FLUSH_MAX_MILLIS: u32 = 61;

/// The chips of the Waveshare board and the sensors wired to it, each with
/// the sensors that go missing with it.
const MOCK_I2C_DEVICES: [(&str, &[SensorType]); 8] = [
    ("SHT40", &[SensorType::Temperature, SensorType::Humidity]),
    ("SCD41", &[SensorType::Co2]),
    ("BH1750", &[SensorType::Lux]),
    ("BMP388", &[SensorType::Pressure]),
    ("DS3231", &[]),
    ("FT3168", &[]),
    ("QMI8658", &[]),
    ("PCF85063", &[]),
];

/// Panic message shown by the screenshot of the last-panic section.
pub const MOCK_PANIC_MESSAGE: &str = "crates/baro-firmware/src/bin/main.rs:412: index out of bounds: the len is 20 but the index is 23";

/// The device status a healthy board would report `uptime_secs` after boot,
/// at Unix time `now_secs`, with the chips behind `faults` absent.
pub fn mock_device_status(
    profile: &DisplayProfile,
    faults: &SensorFaults,
    now_secs: u64,
    uptime_secs: u64,
    last_panic: Option<&str>,
) -> DeviceStatus {
    let mut status = DeviceStatus::unknown();
    status.firmware_version = Some(MOCK_FIRMWARE_VERSION);
    status.uptime_secs = Some(uptime_secs);
    status.reset_cause = Some(ResetCause::PowerOn.with_panic_record(false));
    if let Some(message) = last_panic {
        status.reset_cause = Some(ResetCause::Panic);
        let mut text = PanicMessage::new();
        for ch in message.chars() {
            if text.push(ch).is_err() {
                break;
            }
        }
        status.last_panic = Some(text);
    }

    let mut answering = 0;
    for (name, sensors) in MOCK_I2C_DEVICES {
        let present = !sensors.iter().any(|sensor| faults.missing.contains(sensor));
        // The list is sized for the mock devices.
        let _ = status.i2c_devices.push(I2cDevicePresence { name, present });
    }
    for sensor in SensorType::ALL {
        if !faults.is_missing(*sensor, now_secs as u32) {
            answering += 1;
        }
    }
    status.sensors = Some(SensorCount {
        answering,
        total: SensorType::ALL.len() as u8,
    });

    status.sd_card = Some(SdCardState::Ready {
        size_bytes: MOCK_SD_CARD_BYTES,
    });
    status.wifi = Some(WifiLink::Connected {
        ipv4: Some(MOCK_IPV4),
    });
    status.time = Some(TimeFix {
        source: TimeSource::Ntp,
        unix_secs: now_secs.saturating_sub(uptime_secs) as u32,
        uptime_secs: 0,
    });
    status.heap = Some(MOCK_HEAP);
    status.motion = Some(MOCK_MOTION);
    status.battery = mock_battery();

    let last = FrameSample {
        draw_micros: MOCK_DRAW_MICROS,
        flush_micros: MOCK_FLUSH_MICROS,
        flushed: Some(profile.size()),
    };
    status.frames = Some(FrameReport {
        last,
        interval: Some(FrameSummary {
            frames: MOCK_INTERVAL_FRAMES,
            draw_avg_millis: last.draw_millis(),
            draw_max_millis: MOCK_DRAW_MAX_MILLIS,
            flush_avg_millis: last.flush_millis(),
            flush_max_millis: MOCK_FLUSH_MAX_MILLIS,
            largest_box: last.flushed,
        }),
    });
    status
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
    fn the_mock_status_marks_the_chip_of_a_missing_sensor_absent() {
        let faults = SensorFaults {
            missing: vec![SensorType::Co2],
            intermittent: Vec::new(),
        };
        let status = mock_device_status(&DisplayProfile::ROUND_466, &faults, 10_000, 600, None);
        let present = |name: &str| {
            status
                .i2c_devices
                .iter()
                .find(|device| device.name == name)
                .map(|device| device.present)
        };
        assert_eq!(present("SCD41"), Some(false));
        assert_eq!(present("SHT40"), Some(true));
        assert_eq!(status.sensors.map(|count| count.answering), Some(4));
        assert_eq!(status.unix_time(), Some(10_000));
        assert_eq!(status.last_panic, None);
    }

    #[test]
    fn a_mock_panic_is_reported_as_the_reset_cause() {
        let status = mock_device_status(
            &DisplayProfile::ROUND_466,
            &SensorFaults::default(),
            10_000,
            5,
            Some(MOCK_PANIC_MESSAGE),
        );
        assert_eq!(status.reset_cause, Some(ResetCause::Panic));
        assert_eq!(status.last_panic.as_deref(), Some(MOCK_PANIC_MESSAGE));
    }

    #[test]
    fn history_ends_at_the_current_time() {
        let generator = MockSensorGenerator::new(10_000, SensorFaults::default());
        let history = generator.history(10, 10);
        assert_eq!(history.len(), 10);
        assert_eq!(history[0].timestamp, 9_900);
        assert_eq!(history[9].timestamp, 9_990);
    }

    #[test]
    fn missing_sensors_are_missing_in_live_and_history() {
        let faults = SensorFaults {
            missing: vec![SensorType::Co2],
            intermittent: Vec::new(),
        };
        let mut generator = MockSensorGenerator::new(10_000, faults);
        let live = generator.next_sample(10);
        assert_eq!(live.co2, None);
        assert!(live.temperature.is_some());

        let history = generator.history(3, 10);
        assert!(history.iter().all(|sample| sample.value(CO2).is_none()));
        assert!(
            history
                .iter()
                .all(|sample| sample.value(HUMIDITY).is_some())
        );
    }

    #[test]
    fn intermittent_sensors_drop_out_and_recover() {
        let faults = SensorFaults {
            missing: Vec::new(),
            intermittent: vec![SensorType::Temperature],
        };
        let outage_start = INTERMITTENT_PERIOD_SECS - INTERMITTENT_OUTAGE_SECS;
        assert!(!faults.is_missing(SensorType::Temperature, 0));
        assert!(faults.is_missing(SensorType::Temperature, outage_start));
        assert!(!faults.is_missing(SensorType::Temperature, INTERMITTENT_PERIOD_SECS));
        assert!(!faults.is_missing(SensorType::Humidity, outage_start));
    }
}
