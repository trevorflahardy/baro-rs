//! Battery state estimation for single-cell LiPo power.
//!
//! The board samples the cell through a resistor divider; this module turns
//! the resulting cell voltage into a coarse state of charge. It is pure
//! arithmetic so it can be unit-tested on the host.

/// Cell voltage above which a LiPo is being held at its float voltage by the
/// charger (or has just come off it).
const CHARGED_CELL_MILLIVOLTS: u16 = 4_150;

/// Cell voltage at or below which the UI reports the battery as low.
const LOW_BATTERY_PERCENT: u8 = 15;

/// Readings below this are a floating sense pin, not a battery.
const MIN_PLAUSIBLE_CELL_MILLIVOLTS: u16 = 2_500;

/// Open-circuit voltage to state-of-charge curve for a typical LiPo cell,
/// as `(millivolts, percent)` knots in ascending order.
const LIPO_DISCHARGE_CURVE: [(u16, u8); 11] = [
    (3_300, 0),
    (3_500, 5),
    (3_600, 10),
    (3_700, 20),
    (3_750, 30),
    (3_790, 40),
    (3_830, 50),
    (3_870, 60),
    (3_950, 75),
    (4_050, 90),
    (4_200, 100),
];

/// Snapshot of the battery as seen through the sense divider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryStatus {
    /// Cell voltage in millivolts.
    pub millivolts: u16,
    /// Estimated state of charge, 0-100.
    pub percent: u8,
}

impl BatteryStatus {
    /// Build a status from a measured cell voltage.
    ///
    /// Returns `None` when the voltage is too low to be a connected cell
    /// (USB-only operation, or the sense pin is floating).
    pub fn from_cell_millivolts(millivolts: u16) -> Option<Self> {
        if millivolts < MIN_PLAUSIBLE_CELL_MILLIVOLTS {
            return None;
        }
        Some(Self {
            millivolts,
            percent: percent_from_millivolts(millivolts),
        })
    }

    /// Build a status from the voltage at the sense pin and the divider that
    /// feeds it (`top` between the cell and the pin, `bottom` to ground).
    pub fn from_divider_millivolts(
        sense_millivolts: u16,
        top_ohms: u32,
        bottom_ohms: u32,
    ) -> Option<Self> {
        if bottom_ohms == 0 {
            return None;
        }
        let cell =
            sense_millivolts as u64 * (top_ohms as u64 + bottom_ohms as u64) / bottom_ohms as u64;
        Self::from_cell_millivolts(u16::try_from(cell).unwrap_or(u16::MAX))
    }

    /// Whether the cell is low enough that the user should be told.
    pub const fn is_low(&self) -> bool {
        self.percent <= LOW_BATTERY_PERCENT
    }

    /// Whether the cell sits at the charger's float voltage.
    pub const fn is_full(&self) -> bool {
        self.millivolts >= CHARGED_CELL_MILLIVOLTS
    }
}

/// Linearly interpolate the discharge curve.
fn percent_from_millivolts(millivolts: u16) -> u8 {
    let (first_mv, first_pct) = LIPO_DISCHARGE_CURVE[0];
    if millivolts <= first_mv {
        return first_pct;
    }

    for pair in LIPO_DISCHARGE_CURVE.windows(2) {
        let (low_mv, low_pct) = pair[0];
        let (high_mv, high_pct) = pair[1];
        if millivolts <= high_mv {
            let span_mv = (high_mv - low_mv) as u32;
            let span_pct = (high_pct - low_pct) as u32;
            let offset_mv = (millivolts - low_mv) as u32;
            return low_pct + (offset_mv * span_pct / span_mv) as u8;
        }
    }

    LIPO_DISCHARGE_CURVE[LIPO_DISCHARGE_CURVE.len() - 1].1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_endpoints_and_clamping() {
        assert_eq!(percent_from_millivolts(3_000), 0);
        assert_eq!(percent_from_millivolts(3_300), 0);
        assert_eq!(percent_from_millivolts(4_200), 100);
        assert_eq!(percent_from_millivolts(4_350), 100);
    }

    #[test]
    fn curve_interpolates_between_knots() {
        assert_eq!(percent_from_millivolts(3_830), 50);
        assert_eq!(percent_from_millivolts(3_850), 55);
    }

    #[test]
    fn curve_is_monotonic() {
        let mut previous = 0;
        for millivolts in (3_200..=4_300).step_by(10) {
            let percent = percent_from_millivolts(millivolts);
            assert!(percent >= previous, "dropped at {millivolts} mV");
            previous = percent;
        }
    }

    #[test]
    fn divider_scales_back_to_cell_voltage() {
        // Rev A board: 100k / 100k, so the pin sees half the cell voltage.
        let status = BatteryStatus::from_divider_millivolts(1_915, 100_000, 100_000)
            .expect("3.83 V is a plausible cell voltage");
        assert_eq!(status.millivolts, 3_830);
        assert_eq!(status.percent, 50);
        assert!(!status.is_low());
        assert!(!status.is_full());
    }

    #[test]
    fn floating_pin_is_not_a_battery() {
        assert_eq!(
            BatteryStatus::from_divider_millivolts(40, 100_000, 100_000),
            None
        );
        assert_eq!(
            BatteryStatus::from_divider_millivolts(2_000, 100_000, 0),
            None
        );
    }
}
