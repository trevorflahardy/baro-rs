//! Boot-time I2C bus scan: probe every valid 7-bit address once and log what
//! answered, so a wiring mistake shows up in the first lines of the log.
//!
//! Naming and classification live in `baro_core::i2c_scan`; this module only
//! touches the bus. The scan never fails: any bus error on an address counts
//! as no answer.

use baro_core::async_i2c_bus::AsyncI2cDevice;
use baro_core::diagnostics::{I2cDevicePresence, MAX_I2C_DEVICES};
use baro_core::i2c_scan::{
    self, FIRST_PROBE_ADDRESS, KnownDevice, LAST_PROBE_ADDRESS, ScanReport, ScanResult,
    probe_addresses,
};
use embassy_time::{Duration, Instant, with_timeout};
use embedded_hal_async::i2c::I2c as _;
use heapless::Vec;
use log::{info, warn};

use crate::board::{self, I2cBus};

/// Longest a single probe may take. An address-only frame lasts about 25 µs
/// at 400 kHz; the bus is configured without a timeout, so this is what keeps
/// a slave holding SCL or SDA low from hanging boot. Abandoning the transfer
/// makes esp-hal clear the bus, which it bounds at 50 ms.
const PROBE_TIMEOUT_MS: u64 = 10;

/// Upper bound on the whole scan; addresses not reached by then count as no
/// answer. A healthy scan of 112 addresses takes a few milliseconds.
const SCAN_BUDGET_MS: u64 = 250;

/// Devices on the external header. Expectations follow this crate's features:
/// `baro-core` is always built with its defaults, so its own `cfg!` would not
/// reflect a firmware built without a sensor.
const EXTERNAL_DEVICES: &[KnownDevice] = &[
    i2c_scan::SHT40.expected_if(cfg!(feature = "sensor-sht40")),
    i2c_scan::SCD41.expected_if(cfg!(feature = "sensor-scd41")),
    i2c_scan::BH1750.expected_if(cfg!(feature = "sensor-bh1750")),
    i2c_scan::BMP388.expected_if(cfg!(feature = "sensor-bmp388")),
    i2c_scan::DS3231.expected_if(cfg!(feature = "rtc-ds3231")),
    i2c_scan::DS3231_MODULE_EEPROM,
];

/// Every part the firmware can name on the bus: the external devices and
/// the board's own.
pub const DEVICE_GROUPS: [&[KnownDevice]; 2] = [EXTERNAL_DEVICES, board::I2C_DEVICES];

/// Outcome of probing one address.
enum Probe {
    Acknowledged,
    NoAnswer,
    TimedOut,
}

/// Probe `address` with a zero-length write: START, address + W, STOP.
///
/// Chosen over a one-byte read because:
/// - esp-hal 1.2 drops zero-length reads from a transaction without touching
///   the bus, so an empty read would "succeed" at every address, while an
///   empty write is sent as an address-only frame and reports the NACK;
/// - the SHT40 NACKs a read header while it has no result ready (the
///   `sht4x` driver waits before reading the serial number for this reason),
///   so a correctly wired, idle SHT40 could look missing;
/// - no device on this bus acts on an address-only write: each needs a
///   command or register byte first.
async fn probe(bus: &I2cBus, address: u8) -> Probe {
    let mut device = AsyncI2cDevice::new(bus);
    let timeout = Duration::from_millis(PROBE_TIMEOUT_MS);
    match with_timeout(timeout, device.write(address, &[])).await {
        Ok(Ok(())) => Probe::Acknowledged,
        Ok(Err(_)) => Probe::NoAnswer,
        Err(_) => Probe::TimedOut,
    }
}

/// Probe every address once, stopping early if the bus stops responding.
async fn scan(bus: &I2cBus) -> ScanResult {
    let mut result = ScanResult::new();
    let deadline = Instant::now() + Duration::from_millis(SCAN_BUDGET_MS);

    for address in probe_addresses() {
        if Instant::now() >= deadline {
            warn!(
                "I2C scan: stopped at 0x{:02X} after {} ms; later addresses not probed",
                address, SCAN_BUDGET_MS
            );
            break;
        }
        match probe(bus, address).await {
            Probe::Acknowledged => result.record(address),
            Probe::NoAnswer => {}
            Probe::TimedOut => {
                warn!(
                    "I2C scan: bus did not complete a probe of 0x{:02X} within {} ms \
                     (SDA or SCL held low?); scan stopped",
                    address, PROBE_TIMEOUT_MS
                );
                break;
            }
        }
    }
    result
}

/// Every expected device, with whether it answered.
pub type ExpectedDevices = Vec<I2cDevicePresence, MAX_I2C_DEVICES>;

/// Scan the shared bus and log one line per responding address, a summary,
/// and a warning for each expected device that did not answer. Returns the
/// expected devices for the diagnostics page.
pub async fn log_bus_scan(bus: &I2cBus) -> ExpectedDevices {
    info!(
        "I2C scan: probing 0x{:02X}..=0x{:02X}",
        FIRST_PROBE_ADDRESS, LAST_PROBE_ADDRESS
    );
    let device_groups = DEVICE_GROUPS;
    let result = scan(bus).await;
    let report = ScanReport::new(result, &device_groups);

    for responder in report.responders() {
        info!("I2C scan: {}", responder);
    }
    info!("I2C scan: {}", report.summary());
    for missing in report.missing() {
        warn!("I2C scan: {}", missing);
    }

    device_groups
        .iter()
        .flat_map(|group| group.iter())
        .filter(|device| device.expected)
        .map(|device| I2cDevicePresence {
            name: device.name,
            present: device.is_present_in(&result),
        })
        .take(MAX_I2C_DEVICES)
        .collect()
}
