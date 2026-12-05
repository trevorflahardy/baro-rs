//! Statistics calculations for trend data

use crate::sensors::SensorType;

/// Number of statistics shown (avg, min, max).
pub(super) const STAT_COUNT: usize = 3;

/// Statistics for a time window
///
/// `avg`, `min` and `max` are meaningful only when `count` is non-zero; a
/// window without a valid reading has `count == 0`.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct TrendStats {
    /// Average value in stored fixed-point units
    pub(super) avg: i32,
    /// Minimum value in stored fixed-point units
    pub(super) min: i32,
    /// Maximum value in stored fixed-point units
    pub(super) max: i32,
    /// Number of valid samples
    pub(super) count: usize,
}

impl TrendStats {
    /// Avg, min and max, labelled, in `sensor`'s display unit; every value is
    /// `None` when the window holds no reading.
    pub(super) fn labelled_values(
        &self,
        sensor: SensorType,
    ) -> [(&'static str, Option<f32>); STAT_COUNT] {
        let shown =
            |stored: i32| (self.count > 0).then(|| sensor.display_value_from_stored(stored));
        [
            ("Avg", shown(self.avg)),
            ("Min", shown(self.min)),
            ("Max", shown(self.max)),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_window_has_no_values() {
        let values = TrendStats::default().labelled_values(SensorType::Co2);
        assert!(values.iter().all(|(_, value)| value.is_none()));
    }

    #[test]
    fn values_convert_to_display_units() {
        let stats = TrendStats {
            avg: 21_000,
            min: 20_000,
            max: 22_000,
            count: 3,
        };
        assert_eq!(
            stats.labelled_values(SensorType::Temperature),
            [
                ("Avg", Some(21.0)),
                ("Min", Some(20.0)),
                ("Max", Some(22.0))
            ]
        );
    }
}
