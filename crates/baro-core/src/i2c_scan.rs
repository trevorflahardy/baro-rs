//! Platform-independent half of the boot-time I2C bus scan.
//!
//! The firmware probes every valid 7-bit address once and records which ones
//! acknowledged in a [`ScanResult`]. A [`ScanReport`] matches that result
//! against tables of [`KnownDevice`]s and yields the log lines: one per
//! responding address, a summary, and one per expected device that did not
//! answer. The bus access itself stays in the firmware.

use core::fmt;
use core::ops::RangeInclusive;

/// Lowest address probed; 0x00..=0x07 are reserved by the I2C specification.
pub const FIRST_PROBE_ADDRESS: u8 = 0x08;

/// Highest address probed; 0x78..=0x7F are reserved for 10-bit addressing
/// and future use.
pub const LAST_PROBE_ADDRESS: u8 = 0x77;

/// Highest 7-bit address; [`ScanResult`] holds one bit for each address up to it.
const MAX_7BIT_ADDRESS: u8 = 0x7F;

/// SHT40 temperature and humidity sensor (`sht4x` default, SHT40-AD1B).
const SHT40_ADDRESS: u8 = 0x44;

/// SCD41 CO2 sensor (fixed address).
const SCD41_ADDRESS: u8 = 0x62;

/// BH1750 light sensor with its ADDR pin low, as the firmware drives it.
const BH1750_ADDRESS: u8 = 0x23;

/// BMP388 pressure sensor with SDO low (`Address::Primary`), as the firmware drives it.
const BMP388_ADDRESS: u8 = 0x76;

/// DS3231 real-time clock (fixed address).
const DS3231_ADDRESS: u8 = 0x68;

/// AT24C32 EEPROM on ZS-042 DS3231 modules, with its A0..A2 jumpers open.
const DS3231_MODULE_EEPROM_ADDRESS: u8 = 0x57;

// External devices the firmware drives. Each is expected by default; the
// firmware clears that with [`KnownDevice::expected_if`] for sensors whose
// cargo feature it is built without, so they are still named when they
// answer but never reported missing.
pub const SHT40: KnownDevice = KnownDevice::new("SHT40", &[SHT40_ADDRESS], true);
pub const SCD41: KnownDevice = KnownDevice::new("SCD41", &[SCD41_ADDRESS], true);
pub const BH1750: KnownDevice = KnownDevice::new("BH1750", &[BH1750_ADDRESS], true);
pub const BMP388: KnownDevice = KnownDevice::new("BMP388", &[BMP388_ADDRESS], true);
pub const DS3231: KnownDevice = KnownDevice::new("DS3231", &[DS3231_ADDRESS], true);

/// The EEPROM that ships on common DS3231 modules. Nothing reads it; it is
/// named so it is not reported as unknown, and never expected.
pub const DS3231_MODULE_EEPROM: KnownDevice = KnownDevice::new(
    "AT24C32 EEPROM (DS3231 module)",
    &[DS3231_MODULE_EEPROM_ADDRESS],
    false,
);

/// Every address the scan probes, in order.
pub fn probe_addresses() -> RangeInclusive<u8> {
    FIRST_PROBE_ADDRESS..=LAST_PROBE_ADDRESS
}

/// A part the firmware can name by its I2C address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownDevice {
    /// Part name as it appears in the log.
    pub name: &'static str,
    /// Every address the part may answer at; an answer at any one of them
    /// counts as present (e.g. the QMI8658 at 0x6A or 0x6B, set by SA0).
    pub addresses: &'static [u8],
    /// Whether this build expects the part on the bus.
    pub expected: bool,
}

impl KnownDevice {
    pub const fn new(name: &'static str, addresses: &'static [u8], expected: bool) -> Self {
        Self {
            name,
            addresses,
            expected,
        }
    }

    /// The same part, expected only when `enabled` (e.g. its cargo feature is on).
    pub const fn expected_if(self, enabled: bool) -> Self {
        Self {
            expected: self.expected && enabled,
            ..self
        }
    }

    /// Whether the part may answer at `address`.
    pub fn answers_at(&self, address: u8) -> bool {
        self.addresses.contains(&address)
    }

    /// Whether the part answered at any of its addresses.
    pub fn is_present_in(&self, scan: &ScanResult) -> bool {
        self.addresses
            .iter()
            .any(|&address| scan.responded(address))
    }
}

/// The set of addresses that acknowledged a probe: one bit per 7-bit address.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ScanResult {
    responded: u128,
}

impl ScanResult {
    pub const fn new() -> Self {
        Self { responded: 0 }
    }

    /// Mark `address` as having acknowledged. Values above 0x7F are not
    /// 7-bit addresses and are ignored.
    pub fn record(&mut self, address: u8) {
        if address <= MAX_7BIT_ADDRESS {
            self.responded |= 1u128 << address;
        }
    }

    /// Whether `address` acknowledged.
    pub fn responded(&self, address: u8) -> bool {
        address <= MAX_7BIT_ADDRESS && self.responded & (1u128 << address) != 0
    }

    /// Acknowledged addresses in ascending order.
    pub fn addresses(&self) -> impl Iterator<Item = u8> + '_ {
        (0..=MAX_7BIT_ADDRESS).filter(|&address| self.responded(address))
    }

    /// How many addresses acknowledged.
    pub fn count(&self) -> u32 {
        self.responded.count_ones()
    }
}

/// A scan matched against groups of known devices (e.g. the external header
/// and the board's own parts).
#[derive(Debug, Clone, Copy)]
pub struct ScanReport<'a> {
    scan: ScanResult,
    device_groups: &'a [&'a [KnownDevice]],
}

impl<'a> ScanReport<'a> {
    pub fn new(scan: ScanResult, device_groups: &'a [&'a [KnownDevice]]) -> Self {
        Self {
            scan,
            device_groups,
        }
    }

    fn devices(&self) -> impl Iterator<Item = &'a KnownDevice> + 'a {
        self.device_groups.iter().flat_map(|group| group.iter())
    }

    /// The known device that may answer at `address`, if any.
    pub fn identify(&self, address: u8) -> Option<&'a KnownDevice> {
        self.devices().find(|device| device.answers_at(address))
    }

    /// One entry per acknowledged address, in ascending order.
    pub fn responders(&self) -> impl Iterator<Item = Responder<'a>> + '_ {
        self.scan.addresses().map(|address| Responder {
            address,
            device: self.identify(address),
        })
    }

    /// Expected devices that answered at none of their addresses.
    pub fn missing(&self) -> impl Iterator<Item = MissingDevice<'a>> + '_ {
        self.devices()
            .filter(|device| device.expected && !device.is_present_in(&self.scan))
            .map(MissingDevice)
    }

    /// Counts for the summary line.
    pub fn summary(&self) -> ScanSummary {
        let known = self
            .responders()
            .filter(|responder| responder.device.is_some())
            .count();
        ScanSummary {
            answered: self.scan.count() as usize,
            known,
            missing: self.missing().count(),
        }
    }
}

/// An acknowledged address and the device it belongs to, when known.
///
/// Displays as `0x44 SHT40` or `0x2A unknown device`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Responder<'a> {
    pub address: u8,
    pub device: Option<&'a KnownDevice>,
}

impl fmt::Display for Responder<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.device {
            Some(device) => write!(f, "0x{:02X} {}", self.address, device.name),
            None => write!(f, "0x{:02X} unknown device", self.address),
        }
    }
}

/// An expected device that did not answer.
///
/// Displays as `expected SHT40 at 0x44 did not answer`, listing every
/// address the device may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissingDevice<'a>(pub &'a KnownDevice);

impl fmt::Display for MissingDevice<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "expected {} at ", self.0.name)?;
        for (index, address) in self.0.addresses.iter().enumerate() {
            if index > 0 {
                f.write_str(" or ")?;
            }
            write!(f, "0x{address:02X}")?;
        }
        f.write_str(" did not answer")
    }
}

/// Totals of one scan.
///
/// Displays as `3 addresses answered (2 known, 1 unknown), 1 expected device missing`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanSummary {
    pub answered: usize,
    pub known: usize,
    pub missing: usize,
}

impl ScanSummary {
    pub fn unknown(&self) -> usize {
        self.answered.saturating_sub(self.known)
    }
}

impl fmt::Display for ScanSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} answered ({} known, {} unknown), {} expected {} missing",
            self.answered,
            plural(self.answered, "address", "addresses"),
            self.known,
            self.unknown(),
            self.missing,
            plural(self.missing, "device", "devices"),
        )
    }
}

fn plural(count: usize, one: &'static str, many: &'static str) -> &'static str {
    if count == 1 { one } else { many }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;

    const SENSOR: KnownDevice = KnownDevice::new("SENSOR", &[0x44], true);
    const STRAPPED: KnownDevice = KnownDevice::new("STRAPPED", &[0x6A, 0x6B], true);
    const OPTIONAL: KnownDevice = KnownDevice::new("OPTIONAL", &[0x57], false);
    const EXTERNAL: &[KnownDevice] = &[SENSOR, OPTIONAL];
    const BOARD: &[KnownDevice] = &[STRAPPED];
    const GROUPS: &[&[KnownDevice]] = &[EXTERNAL, BOARD];

    fn scan_of(addresses: &[u8]) -> ScanResult {
        let mut scan = ScanResult::new();
        for &address in addresses {
            scan.record(address);
        }
        scan
    }

    fn responder_lines(report: &ScanReport<'_>) -> Vec<String> {
        report.responders().map(|r| r.to_string()).collect()
    }

    fn missing_lines(report: &ScanReport<'_>) -> Vec<String> {
        report.missing().map(|m| m.to_string()).collect()
    }

    #[test]
    fn probe_range_covers_every_unreserved_address() {
        let addresses: Vec<u8> = probe_addresses().collect();
        assert_eq!(addresses.first(), Some(&0x08));
        assert_eq!(addresses.last(), Some(&0x77));
        assert_eq!(addresses.len(), 112);
    }

    #[test]
    fn scan_result_records_and_lists_in_order() {
        let scan = scan_of(&[0x76, 0x08, 0x44, 0x44]);
        assert_eq!(scan.count(), 3);
        assert!(scan.responded(0x44));
        assert!(!scan.responded(0x45));
        assert_eq!(scan.addresses().collect::<Vec<_>>(), [0x08, 0x44, 0x76]);
    }

    #[test]
    fn scan_result_ignores_non_7bit_addresses() {
        let scan = scan_of(&[0x80, 0xFF]);
        assert_eq!(scan.count(), 0);
        assert!(!scan.responded(0x80));
    }

    #[test]
    fn all_present_lists_names_and_reports_nothing_missing() {
        let report = ScanReport::new(scan_of(&[0x44, 0x6A]), GROUPS);
        assert_eq!(responder_lines(&report), ["0x44 SENSOR", "0x6A STRAPPED"]);
        assert!(missing_lines(&report).is_empty());
        assert_eq!(
            report.summary().to_string(),
            "2 addresses answered (2 known, 0 unknown), 0 expected devices missing"
        );
    }

    #[test]
    fn unknown_address_is_labelled_unknown() {
        let report = ScanReport::new(scan_of(&[0x2A, 0x44, 0x6B]), GROUPS);
        assert_eq!(
            responder_lines(&report),
            ["0x2A unknown device", "0x44 SENSOR", "0x6B STRAPPED"]
        );
        let summary = report.summary();
        assert_eq!(summary.known, 2);
        assert_eq!(summary.unknown(), 1);
    }

    #[test]
    fn expected_device_that_did_not_answer_is_missing() {
        let report = ScanReport::new(scan_of(&[0x6A]), GROUPS);
        assert_eq!(
            missing_lines(&report),
            ["expected SENSOR at 0x44 did not answer"]
        );
        assert_eq!(
            report.summary().to_string(),
            "1 address answered (1 known, 0 unknown), 1 expected device missing"
        );
    }

    #[test]
    fn multi_address_device_is_missing_only_when_no_address_answered() {
        let report = ScanReport::new(scan_of(&[0x44]), GROUPS);
        assert_eq!(
            missing_lines(&report),
            ["expected STRAPPED at 0x6A or 0x6B did not answer"]
        );
    }

    #[test]
    fn unexpected_device_is_named_but_never_missing() {
        let report = ScanReport::new(scan_of(&[0x57]), GROUPS);
        assert_eq!(responder_lines(&report), ["0x57 OPTIONAL"]);
        let missing = missing_lines(&report);
        assert!(!missing.iter().any(|line| line.contains("OPTIONAL")));
        assert_eq!(missing.len(), 2);
    }

    #[test]
    fn empty_bus_reports_every_expected_device() {
        let report = ScanReport::new(ScanResult::new(), GROUPS);
        assert_eq!(report.responders().count(), 0);
        assert_eq!(
            report.summary().to_string(),
            "0 addresses answered (0 known, 0 unknown), 2 expected devices missing"
        );
    }

    const EXTERNAL_DEVICES: &[KnownDevice] =
        &[SHT40, SCD41, BH1750, BMP388, DS3231, DS3231_MODULE_EEPROM];

    #[test]
    fn external_devices_are_in_range_and_never_share_an_address() {
        let mut seen = ScanResult::new();
        for device in EXTERNAL_DEVICES {
            for &address in device.addresses {
                assert!(
                    probe_addresses().contains(&address),
                    "{} at 0x{address:02X} is outside the probed range",
                    device.name
                );
                assert!(!seen.responded(address), "0x{address:02X} is listed twice");
                seen.record(address);
            }
        }
    }

    #[test]
    fn expected_if_can_only_clear_the_expectation() {
        assert!(SHT40.expected_if(true).expected);
        assert!(!SHT40.expected_if(false).expected);
        assert!(!DS3231_MODULE_EEPROM.expected_if(true).expected);
        assert_eq!(SHT40.expected_if(false).addresses, SHT40.addresses);
    }

    #[test]
    fn disabled_sensor_is_named_but_not_missing() {
        let external = [SHT40.expected_if(false), SCD41];
        let groups: [&[KnownDevice]; 1] = [&external];
        let report = ScanReport::new(scan_of(&[0x44]), &groups);
        assert_eq!(responder_lines(&report), ["0x44 SHT40"]);
        assert_eq!(
            missing_lines(&report),
            ["expected SCD41 at 0x62 did not answer"]
        );
        let report = ScanReport::new(ScanResult::new(), &groups);
        assert_eq!(report.missing().count(), 1);
    }

    #[test]
    fn found_sensor_lines_match_the_log_format() {
        let report = ScanReport::new(scan_of(&[0x44, 0x62]), &[EXTERNAL_DEVICES]);
        assert_eq!(responder_lines(&report), ["0x44 SHT40", "0x62 SCD41"]);
    }
}
