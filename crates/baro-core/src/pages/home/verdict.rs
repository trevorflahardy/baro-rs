//! The one-word summary of the air at the centre of the face.

use crate::metrics::QualityLevel;
use crate::sensors::SensorType;
use crate::ui::core::SensorData;

/// What the face says about the readings as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    /// No sample has arrived yet.
    Waiting,
    /// This many sensors have no reading. The air is not judged while any
    /// sensor is silent: a verdict would vouch for something unmeasured.
    Missing(usize),
    /// Every sensor reports; `level` is the worst of them and `driver` the
    /// first sensor at that level.
    Level {
        level: QualityLevel,
        driver: SensorType,
    },
}

impl Verdict {
    pub(super) fn of(latest: Option<&SensorData>) -> Self {
        let Some(data) = latest else {
            return Self::Waiting;
        };
        let missing = SensorType::ALL
            .iter()
            .filter(|sensor| sensor.value_from(data).is_none())
            .count();
        if missing > 0 {
            return Self::Missing(missing);
        }

        let worst = SensorType::ALL
            .iter()
            .filter_map(|sensor| {
                let value = sensor.value_from(data)?;
                Some((QualityLevel::assess(*sensor, value), *sensor))
            })
            // `min_by_key` keeps the first of equals, so ties go to the
            // sensor listed first.
            .min_by_key(|(level, _)| level.sort_key());
        match worst {
            Some((level, driver)) => Self::Level { level, driver },
            None => Self::Waiting,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean_air() -> SensorData {
        SensorData {
            temperature: Some(21.0),
            humidity: Some(45.0),
            co2: Some(500.0),
            lux: Some(300.0),
            pressure: Some(1013.0),
            timestamp: 0,
        }
    }

    #[test]
    fn nothing_is_judged_before_the_first_sample() {
        assert_eq!(Verdict::of(None), Verdict::Waiting);
    }

    #[test]
    fn a_missing_sensor_replaces_the_verdict() {
        let mut data = clean_air();
        data.co2 = None;
        data.lux = None;
        assert_eq!(Verdict::of(Some(&data)), Verdict::Missing(2));
    }

    #[test]
    fn the_worst_sensor_drives_the_verdict() {
        let mut data = clean_air();
        data.co2 = Some(5000.0);
        assert_eq!(
            Verdict::of(Some(&data)),
            Verdict::Level {
                level: QualityLevel::Bad,
                driver: SensorType::Co2,
            }
        );
    }
}
