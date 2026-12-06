//! How a reading maps onto a ring gauge, shared by the face and the dial.

use crate::config::TemperatureUnit;
use crate::sensors::SensorType;

/// A gauge is three quarters of a ring, open at the bottom.
pub(super) const GAUGE_SWEEP_DECIDEGREES: i32 = 2700;
/// Where a gauge starts: lower left, clockwise from 3 o'clock.
pub(super) const GAUGE_START_DECIDEGREES: i32 = 1350;
/// Smallest filled sweep, so a reading at the bottom of the range still
/// shows as a dot of colour rather than an empty track.
const GAUGE_MIN_SWEEP_DECIDEGREES: i32 = 10;

/// Range a gauge spans for each sensor, in the sensor's display unit.
const fn range(sensor: SensorType) -> (f32, f32) {
    match sensor {
        SensorType::Temperature => (10.0, 35.0),
        SensorType::Humidity => (0.0, 100.0),
        SensorType::Co2 => (400.0, 2000.0),
        SensorType::Lux => (0.0, 1000.0),
        SensorType::Pressure => (960.0, 1060.0),
    }
}

/// Where `value` sits in the sensor's gauge range, from 0 to 1.
pub(super) fn fraction(sensor: SensorType, value: f32) -> f32 {
    let (low, high) = range(sensor);
    ((value - low) / (high - low)).clamp(0.0, 1.0)
}

/// Sweep of the filled part of a gauge showing `fraction` of its range.
pub(super) fn filled_sweep(fraction: f32) -> i32 {
    ((GAUGE_SWEEP_DECIDEGREES as f32 * fraction.clamp(0.0, 1.0)) as i32)
        .max(GAUGE_MIN_SWEEP_DECIDEGREES)
}

/// A reading converted to the unit it is shown in.
pub(super) fn shown_value(sensor: SensorType, value: f32, unit: TemperatureUnit) -> f32 {
    if sensor == SensorType::Temperature {
        unit.convert(value)
    } else {
        value
    }
}

/// The unit label shown next to a sensor's reading.
pub(super) const fn shown_unit(sensor: SensorType, unit: TemperatureUnit) -> &'static str {
    match sensor {
        SensorType::Temperature => unit.unit_label(),
        _ => sensor.unit(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fraction_is_clamped_to_the_range() {
        assert_eq!(fraction(SensorType::Co2, 100.0), 0.0);
        assert_eq!(fraction(SensorType::Co2, 5000.0), 1.0);
        assert_eq!(fraction(SensorType::Humidity, 50.0), 0.5);
    }

    #[test]
    fn an_empty_gauge_still_shows_a_dot() {
        assert_eq!(filled_sweep(0.0), GAUGE_MIN_SWEEP_DECIDEGREES);
        assert_eq!(filled_sweep(1.0), GAUGE_SWEEP_DECIDEGREES);
        assert_eq!(filled_sweep(2.0), GAUGE_SWEEP_DECIDEGREES);
    }

    #[test]
    fn only_temperature_follows_the_unit_setting() {
        let fahrenheit = TemperatureUnit::Fahrenheit;
        assert_eq!(shown_value(SensorType::Temperature, 0.0, fahrenheit), 32.0);
        assert_eq!(shown_value(SensorType::Humidity, 40.0, fahrenheit), 40.0);
        assert_eq!(shown_unit(SensorType::Temperature, fahrenheit), "°F");
        assert_eq!(shown_unit(SensorType::Co2, fahrenheit), "ppm");
    }
}
