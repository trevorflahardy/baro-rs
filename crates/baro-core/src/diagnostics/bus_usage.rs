//! How much of the shared I2C bus each device takes: transfers and the time
//! the bus was held for them, counted per address over a window and logged.
//!
//! The bus handle ([`crate::async_i2c_bus::AsyncI2cDevice`]) records every
//! transfer here while it holds the bus, so the figures are bus time only:
//! a sensor that waits for a conversion with the bus free costs nothing.

use core::cell::RefCell;
use core::fmt;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::Duration;

use crate::i2c_scan::KnownDevice;

/// Addresses counted one by one in a window. The bus holds about a dozen
/// devices; transfers to any further address (the boot scan probes them
/// all) are counted together as "other".
pub const MAX_TRACKED_ADDRESSES: usize = 16;

const MICROS_PER_MILLI: u64 = 1_000;

/// Hundredths of a percent in a whole: busy time is logged to 0.01 %.
const BASIS_POINTS_PER_WHOLE: u64 = 10_000;
const BASIS_POINTS_PER_PERCENT: u64 = 100;

/// Transfers and bus time of one address (or of the "other" bucket).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AddressUsage {
    pub transfers: u32,
    pub held_micros: u64,
    pub longest_micros: u64,
}

impl AddressUsage {
    fn record(&mut self, held: Duration) {
        let micros = held.as_micros();
        self.transfers = self.transfers.saturating_add(1);
        self.held_micros = self.held_micros.saturating_add(micros);
        self.longest_micros = self.longest_micros.max(micros);
    }
}

/// Bus usage over one window, by address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BusUsage {
    addresses: [Option<(u8, AddressUsage)>; MAX_TRACKED_ADDRESSES],
    other: AddressUsage,
}

impl Default for BusUsage {
    fn default() -> Self {
        Self::new()
    }
}

impl BusUsage {
    pub const fn new() -> Self {
        Self {
            addresses: [None; MAX_TRACKED_ADDRESSES],
            other: AddressUsage {
                transfers: 0,
                held_micros: 0,
                longest_micros: 0,
            },
        }
    }

    /// Count one transfer to `address` that held the bus for `held`.
    pub fn record(&mut self, address: u8, held: Duration) {
        let mut free_slot = None;
        for (index, slot) in self.addresses.iter_mut().enumerate() {
            match slot {
                Some((tracked, usage)) if *tracked == address => {
                    usage.record(held);
                    return;
                }
                None if free_slot.is_none() => free_slot = Some(index),
                _ => {}
            }
        }
        match free_slot {
            Some(index) => {
                let mut usage = AddressUsage::default();
                usage.record(held);
                self.addresses[index] = Some((address, usage));
            }
            None => self.other.record(held),
        }
    }

    /// Usage of one address, if it had a transfer in this window.
    pub fn of(&self, address: u8) -> Option<AddressUsage> {
        self.addresses
            .iter()
            .flatten()
            .find(|(tracked, _)| *tracked == address)
            .map(|(_, usage)| *usage)
    }

    /// Usage of the addresses past [`MAX_TRACKED_ADDRESSES`].
    pub fn other(&self) -> AddressUsage {
        self.other
    }

    /// Bus time of every transfer in the window.
    pub fn total_held_micros(&self) -> u64 {
        self.addresses
            .iter()
            .flatten()
            .map(|(_, usage)| usage.held_micros)
            .fold(self.other.held_micros, u64::saturating_add)
    }

    /// Addresses with a transfer, lowest first.
    fn sorted(&self) -> [Option<(u8, AddressUsage)>; MAX_TRACKED_ADDRESSES] {
        let mut sorted = self.addresses;
        sorted.sort_unstable_by_key(|slot| slot.map_or(u16::MAX, |(address, _)| address.into()));
        sorted
    }
}

/// Cross-task home of the current window's [`BusUsage`].
pub struct BusUsageStore {
    usage: Mutex<CriticalSectionRawMutex, RefCell<BusUsage>>,
}

impl Default for BusUsageStore {
    fn default() -> Self {
        Self::new()
    }
}

impl BusUsageStore {
    pub const fn new() -> Self {
        Self {
            usage: Mutex::new(RefCell::new(BusUsage::new())),
        }
    }

    /// Count one transfer. Never blocks for longer than a copy.
    pub fn record(&self, address: u8, held: Duration) {
        self.usage
            .lock(|usage| usage.borrow_mut().record(address, held));
    }

    /// The window so far, and start a new one.
    pub fn take(&self) -> BusUsage {
        self.usage.lock(|usage| usage.replace(BusUsage::new()))
    }
}

/// Usage of the one shared I2C bus.
pub static I2C_BUS_USAGE: BusUsageStore = BusUsageStore::new();

/// Formats a window of [`BusUsage`] as one log line, naming the devices it
/// knows: `busy 0.42 % | 0x44 SHT40 6 x, 0.9 ms, max 0.2 ms | ...`.
pub struct BusUsageReport<'a> {
    pub usage: &'a BusUsage,
    pub window: Duration,
    pub device_groups: &'a [&'a [KnownDevice]],
}

impl BusUsageReport<'_> {
    fn name_of(&self, address: u8) -> &str {
        self.device_groups
            .iter()
            .flat_map(|group| group.iter())
            .find(|device| device.answers_at(address))
            .map_or("unknown", |device| device.name)
    }
}

impl fmt::Display for BusUsageReport<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let window_micros = self.window.as_micros().max(1);
        let busy_basis_points =
            self.usage.total_held_micros() * BASIS_POINTS_PER_WHOLE / window_micros;
        write!(
            f,
            "busy {}.{:02} % of {} s",
            busy_basis_points / BASIS_POINTS_PER_PERCENT,
            busy_basis_points % BASIS_POINTS_PER_PERCENT,
            self.window.as_secs()
        )?;
        for (address, usage) in self.usage.sorted().iter().flatten() {
            write!(f, " | 0x{address:02X} {} ", self.name_of(*address))?;
            write_usage(f, usage)?;
        }
        let other = self.usage.other();
        if other.transfers > 0 {
            f.write_str(" | other ")?;
            write_usage(f, &other)?;
        }
        Ok(())
    }
}

fn write_usage(f: &mut fmt::Formatter<'_>, usage: &AddressUsage) -> fmt::Result {
    f.write_fmt(format_args!("{} x, ", usage.transfers))?;
    write_millis(f, usage.held_micros)?;
    f.write_str(", max ")?;
    write_millis(f, usage.longest_micros)
}

/// Microseconds as milliseconds to one decimal.
fn write_millis(f: &mut fmt::Formatter<'_>, micros: u64) -> fmt::Result {
    let tenths = micros / (MICROS_PER_MILLI / 10);
    write!(f, "{}.{} ms", tenths / 10, tenths % 10)
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::string::ToString;

    use super::*;
    use crate::i2c_scan::{SCD41, SHT40};

    #[test]
    fn transfers_are_counted_per_address() {
        let mut usage = BusUsage::new();
        usage.record(0x44, Duration::from_micros(300));
        usage.record(0x62, Duration::from_micros(1_000));
        usage.record(0x44, Duration::from_micros(500));

        let sht40 = usage.of(0x44).unwrap();
        assert_eq!(sht40.transfers, 2);
        assert_eq!(sht40.held_micros, 800);
        assert_eq!(sht40.longest_micros, 500);
        assert_eq!(usage.of(0x62).unwrap().transfers, 1);
        assert_eq!(usage.of(0x23), None);
        assert_eq!(usage.total_held_micros(), 1_800);
    }

    #[test]
    fn addresses_past_the_table_are_counted_together() {
        let mut usage = BusUsage::new();
        let first_untracked = u8::try_from(MAX_TRACKED_ADDRESSES).unwrap();
        for address in 0..first_untracked + 2 {
            usage.record(address, Duration::from_micros(10));
        }
        assert_eq!(usage.other().transfers, 2);
        assert_eq!(usage.of(first_untracked), None);
        assert_eq!(
            usage.total_held_micros(),
            10 * (u64::from(first_untracked) + 2)
        );
    }

    #[test]
    fn taking_the_window_starts_a_new_one() {
        let store = BusUsageStore::new();
        store.record(0x44, Duration::from_micros(300));
        assert_eq!(store.take().of(0x44).unwrap().transfers, 1);
        assert_eq!(store.take(), BusUsage::new());
    }

    #[test]
    fn the_report_names_devices_and_states_busy_time() {
        let mut usage = BusUsage::new();
        usage.record(0x62, Duration::from_micros(2_500));
        usage.record(0x44, Duration::from_micros(900));
        usage.record(0x44, Duration::from_micros(300));
        usage.record(0x10, Duration::from_micros(100));
        let groups: &[&[KnownDevice]] = &[&[SHT40, SCD41]];
        let report = BusUsageReport {
            usage: &usage,
            window: Duration::from_secs(1),
            device_groups: groups,
        };
        assert_eq!(
            report.to_string(),
            "busy 0.38 % of 1 s | 0x10 unknown 1 x, 0.1 ms, max 0.1 ms \
             | 0x44 SHT40 2 x, 1.2 ms, max 0.9 ms | 0x62 SCD41 1 x, 2.5 ms, max 2.5 ms"
        );
    }
}
