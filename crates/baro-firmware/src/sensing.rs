//! Reading the sensors, each on its own schedule, and sampling them at the
//! storage cadence.
//!
//! Every sensor has a task of its own that reads it every interval, on a
//! fixed timeline ([`ReadSchedule`]), and puts the reading in
//! [`LATEST_READINGS`]. No sensor waits for another: the bus is held for one
//! transfer at a time, so a sensor that waits for a conversion (the SCD41's
//! five seconds) leaves the bus free for the others meanwhile. Each read is
//! bounded by its sensor's timeout; one that fails or is given up makes the
//! sensor's readings missing at once.
//!
//! A sampling task takes the latest readings every
//! [`SAMPLE_INTERVAL_SECS`], with a reading older than its sensor's schedule
//! allows counted as missing, and hands the sample to the accumulator.

#[cfg(any(
    feature = "sensor-sht40",
    feature = "sensor-scd41",
    feature = "sensor-bh1750",
    feature = "sensor-bmp388"
))]
use baro_core::async_i2c_bus::AsyncI2cDevice;
use baro_core::diagnostics::{
    DEVICE_STATUS, ReadOutcome, ReadTiming, SENSOR_READ_STATS, SensorChip, SensorCount,
};
#[cfg(feature = "sensor-bh1750")]
use baro_core::sensors::{BH1750Indexed, BH1750Sensor};
#[cfg(feature = "sensor-bmp388")]
use baro_core::sensors::{BMP388Indexed, BMP388Sensor};
use baro_core::sensors::{
    IndexedSensor, LATEST_READINGS, ReadSchedule, Sensor, SensorError, SensorType,
};
#[cfg(feature = "sensor-scd41")]
use baro_core::sensors::{SCD41Indexed, SCD41Sensor};
#[cfg(feature = "sensor-sht40")]
use baro_core::sensors::{SHT40Indexed, SHT40Sensor};
use baro_core::storage::RawSample;
use embassy_executor::Spawner;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use log::{debug, error, info, warn};

use crate::app_state::FirmwareState;
use crate::board::I2cBus;
use crate::clock;

/// Period of the samples handed to the accumulator, which counts 30 of them
/// to a five-minute rollup (and `StorageManager` 360 to its hour of raw
/// samples), so it stays at ten seconds.
pub const SAMPLE_INTERVAL_SECS: u64 = 10;

/// How long after the sensors' timelines begin the sampling timeline does.
/// Every sensor's first read starts when the readers do, so without it a
/// sample would be taken just as the ten-second sensors begin their next
/// read, from values ten seconds old; a second later their reads (a few
/// hundred milliseconds) have finished. The sampling task starts later in
/// boot than the readers (storage is loaded from the card in between), so
/// it is told when they started.
const SAMPLE_PHASE_OFFSET: Duration = Duration::from_secs(1);

/// When and for how long one sensor is read.
#[derive(Debug, Clone, Copy)]
pub struct SensorSchedule {
    pub chip: SensorChip,
    /// Time from one read's start to the next.
    pub interval: Duration,
    /// Longest a read may take before it is given up.
    pub timeout: Duration,
}

impl SensorSchedule {
    /// Oldest a reading may be and still count. The next reading is due one
    /// interval after this one started and may take up to the timeout, so a
    /// sensor read on schedule never gets older than that.
    pub fn max_age(&self) -> Duration {
        self.interval + self.timeout
    }
}

/// Temperature and humidity: shown live and sampled every ten seconds, so
/// read as often as a sample is taken. A read takes about 10 ms.
#[cfg(feature = "sensor-sht40")]
const SHT40_SCHEDULE: SensorSchedule = SensorSchedule {
    chip: SensorChip::Sht40,
    interval: Duration::from_secs(10),
    timeout: Duration::from_secs(2),
};

/// CO2 moves over minutes, and each single-shot measurement costs the
/// SCD41 five seconds of power: read twice a minute, ten readings per
/// five-minute rollup. A read takes about five seconds, nearly all of it
/// waiting with the bus free; it polls up to five seconds more for late
/// data.
#[cfg(feature = "sensor-scd41")]
const SCD41_SCHEDULE: SensorSchedule = SensorSchedule {
    chip: SensorChip::Scd41,
    interval: Duration::from_secs(30),
    timeout: Duration::from_secs(15),
};

/// Light: shown live and sampled every ten seconds. A high-resolution
/// one-time measurement takes up to 180 ms, waiting with the bus free.
#[cfg(feature = "sensor-bh1750")]
const BH1750_SCHEDULE: SensorSchedule = SensorSchedule {
    chip: SensorChip::Bh1750,
    interval: Duration::from_secs(10),
    timeout: Duration::from_secs(2),
};

/// Pressure moves with the weather, over hours: twice a minute is plenty.
/// The driver resets and configures the chip on every read, in some tens of
/// milliseconds.
#[cfg(feature = "sensor-bmp388")]
const BMP388_SCHEDULE: SensorSchedule = SensorSchedule {
    chip: SensorChip::Bmp388,
    interval: Duration::from_secs(30),
    timeout: Duration::from_secs(2),
};

macro_rules! spawn_task {
    ($spawner:expr, $name:literal, $task:expr) => {
        match $task {
            Ok(token) => $spawner.spawn(token),
            Err(e) => error!("Failed to spawn {} task: {:?}", $name, e),
        }
    };
}

/// Start a reading task for every sensor this firmware is built with. They
/// belong on the bus executor, which work in thread mode cannot hold up.
pub fn spawn_readers(spawner: &Spawner, bus: &'static I2cBus) {
    #[cfg(feature = "sensor-sht40")]
    spawn_task!(spawner, "SHT40", sht40_task(bus));
    #[cfg(feature = "sensor-scd41")]
    spawn_task!(spawner, "SCD41", scd41_task(bus));
    #[cfg(feature = "sensor-bh1750")]
    spawn_task!(spawner, "BH1750", bh1750_task(bus));
    #[cfg(feature = "sensor-bmp388")]
    spawn_task!(spawner, "BMP388", bmp388_task(bus));
    // Unused only when the firmware is built with every sensor feature off.
    let _ = (spawner, bus);
}

/// Start the sampling task. It takes the application state's lock, which a
/// card write holds, so it runs in thread mode with the storage task.
/// `readers_started` is when [`spawn_readers`] ran; samples are taken
/// [`SAMPLE_PHASE_OFFSET`] after the sensors' starts however much later
/// this is called.
pub fn spawn_sampler(
    spawner: &Spawner,
    app_state: &'static FirmwareState,
    readers_started: Instant,
) {
    spawn_task!(
        spawner,
        "sampling",
        sampling_task(app_state, readers_started)
    );
}

#[cfg(feature = "sensor-sht40")]
#[embassy_executor::task]
async fn sht40_task(bus: &'static I2cBus) {
    read_on_schedule(SHT40_SCHEDULE, || {
        SHT40Indexed::from(SHT40Sensor::new(AsyncI2cDevice::new(bus)))
    })
    .await
}

#[cfg(feature = "sensor-scd41")]
#[embassy_executor::task]
async fn scd41_task(bus: &'static I2cBus) {
    read_on_schedule(SCD41_SCHEDULE, || {
        SCD41Indexed::from(SCD41Sensor::new(AsyncI2cDevice::new(bus)))
    })
    .await
}

#[cfg(feature = "sensor-bh1750")]
#[embassy_executor::task]
async fn bh1750_task(bus: &'static I2cBus) {
    read_on_schedule(BH1750_SCHEDULE, || {
        BH1750Indexed::from(BH1750Sensor::new(AsyncI2cDevice::new(bus)))
    })
    .await
}

#[cfg(feature = "sensor-bmp388")]
#[embassy_executor::task]
async fn bmp388_task(bus: &'static I2cBus) {
    read_on_schedule(BMP388_SCHEDULE, || {
        BMP388Indexed::from(BMP388Sensor::new(AsyncI2cDevice::new(bus)))
    })
    .await
}

/// Read one sensor for ever on `schedule`. The driver is built afresh for
/// every read (`new_sensor`), so a sensor that was unplugged or reset comes
/// back on its next read without a reboot.
// Unused only when the firmware is built with every sensor feature off.
#[cfg_attr(
    not(any(
        feature = "sensor-sht40",
        feature = "sensor-scd41",
        feature = "sensor-bh1750",
        feature = "sensor-bmp388"
    )),
    allow(dead_code)
)]
async fn read_on_schedule<S, const START: usize, const COUNT: usize>(
    schedule: SensorSchedule,
    mut new_sensor: impl FnMut() -> IndexedSensor<S, START, COUNT>,
) where
    S: Sensor<COUNT>,
{
    let name = schedule.chip.name();
    info!(
        "{} read every {} ms, given up after {} ms",
        name,
        schedule.interval.as_millis(),
        schedule.timeout.as_millis()
    );
    let mut timeline = ReadSchedule::starting_at(Instant::now(), schedule.interval);
    let mut answering = true;

    loop {
        Timer::at(timeline.next_start()).await;
        let started = Instant::now();
        let mut sensor = new_sensor();
        let outcome = match with_timeout(schedule.timeout, sensor.read_values()).await {
            Ok(Ok(values)) => {
                IndexedSensor::<S, START, COUNT>::record(
                    &LATEST_READINGS,
                    values,
                    Instant::now(),
                    schedule.max_age(),
                );
                ReadOutcome::Answered
            }
            Ok(Err(e)) => {
                IndexedSensor::<S, START, COUNT>::forget(&LATEST_READINGS);
                log_failure(answering, name, &e);
                ReadOutcome::Failed
            }
            Err(_) => {
                IndexedSensor::<S, START, COUNT>::forget(&LATEST_READINGS);
                if answering {
                    error!(
                        "{} gave no answer in {} ms; reading given up",
                        name,
                        schedule.timeout.as_millis()
                    );
                }
                ReadOutcome::GivenUp
            }
        };
        if outcome == ReadOutcome::Answered && !answering {
            info!("{} answers again", name);
        }
        answering = outcome == ReadOutcome::Answered;

        let finished = Instant::now();
        debug!(
            "{} read {:?} in {} ms",
            name,
            outcome,
            finished.saturating_duration_since(started).as_millis()
        );
        let timing = ReadTiming {
            planned: timeline.next_start(),
            started,
            finished,
        };
        SENSOR_READ_STATS.record(schedule.chip, timing, outcome);
        let dropped = timeline.advance(finished);
        if dropped > 0 {
            warn!("{} read overran: {} start(s) dropped", name, dropped);
            SENSOR_READ_STATS.record_missed_starts(schedule.chip, dropped);
        }
    }
}

/// A failed read is logged when the failures start; the per-sensor counts
/// in the heartbeat's report say how many followed.
// Unused only when the firmware is built with every sensor feature off.
#[cfg_attr(
    not(any(
        feature = "sensor-sht40",
        feature = "sensor-scd41",
        feature = "sensor-bh1750",
        feature = "sensor-bmp388"
    )),
    allow(dead_code)
)]
fn log_failure(answering: bool, name: &str, error: &SensorError) {
    if answering {
        error!("{} read failed (non-fatal): {}", name, error);
    }
}

/// Take a sample of the latest readings every [`SAMPLE_INTERVAL_SECS`],
/// stamp it from the clock (in seconds from boot while it is not set) and
/// hand it to the accumulator.
#[allow(clippy::large_stack_frames)]
#[embassy_executor::task]
async fn sampling_task(app_state: &'static FirmwareState, readers_started: Instant) {
    info!("Sampling every {} s", SAMPLE_INTERVAL_SECS);
    let interval = Duration::from_secs(SAMPLE_INTERVAL_SECS);
    // The first sample is the first one on the readers' timeline, moved by
    // the offset, that is still to come and at least one read after their
    // start.
    let mut timeline = ReadSchedule::starting_at(readers_started + SAMPLE_PHASE_OFFSET, interval);
    timeline.advance(Instant::now());
    let mut clock_was_set = clock::unix_now().is_some();

    loop {
        Timer::at(timeline.next_start()).await;
        let values = LATEST_READINGS.snapshot(Instant::now());
        let unix_now = clock::unix_now();
        let timestamp = unix_now.unwrap_or_else(clock::uptime_secs);
        debug!("Sample at {} (unix time): {:?}", timestamp, values);
        let sensors = answering_sensors(&RawSample::new(timestamp, &values));
        DEVICE_STATUS.update(|status| status.sensors = Some(sensors));

        {
            let mut state = app_state.lock().await;
            if let Some(accumulator) = state.accumulator_mut() {
                // Windows begun under seconds from boot cannot be continued
                // in Unix time.
                if unix_now.is_some() && !clock_was_set {
                    accumulator.discard_partial_windows();
                }
                accumulator.add_sample(timestamp, &values).await;
            }
        }
        clock_was_set = unix_now.is_some();

        let dropped = timeline.advance(Instant::now());
        if dropped > 0 {
            warn!("Sampling fell behind: {} sample(s) dropped", dropped);
        }
    }
}

/// How many of the sensors delivered a reading in `sample`.
fn answering_sensors(sample: &RawSample) -> SensorCount {
    let answering = SensorType::ALL
        .iter()
        .filter(|sensor| sample.value(sensor.index()).is_some())
        .count();
    SensorCount {
        answering: u8::try_from(answering).unwrap_or(u8::MAX),
        total: u8::try_from(SensorType::ALL.len()).unwrap_or(u8::MAX),
    }
}
