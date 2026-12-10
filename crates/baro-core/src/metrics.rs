//! Metrics and quality assessment for sensor data
//!
//! This module provides quality level assessment and thresholds for
//! determining environmental quality based on sensor readings.

use crate::sensors::SensorType;
use crate::ui::styling::{
    COLOR_BAD_BACKGROUND, COLOR_BAD_FOREGROUND, COLOR_EXCELLENT_BACKGROUND,
    COLOR_EXCELLENT_FOREGROUND, COLOR_GOOD_BACKGROUND, COLOR_GOOD_FOREGROUND,
    COLOR_POOR_BACKGROUND, COLOR_POOR_FOREGROUND,
};
use embedded_graphics::pixelcolor::Rgb565;

/// Quality level assessment for sensor readings
///
/// Provides standardized quality ratings based on configurable thresholds.
/// Used primarily for display and alerting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityLevel {
    /// Optimal conditions
    Excellent,
    /// Acceptable conditions
    Good,
    /// Sub-optimal conditions
    Poor,
    /// Problematic conditions
    Bad,
}

impl QualityLevel {
    /// Assess quality level for a given sensor reading
    ///
    /// Thresholds are sensor-specific and based on common comfort/safety ranges.
    /// Values are in the same units as the sensor (e.g., °C for temperature).
    pub fn assess(sensor: SensorType, value: f32) -> Self {
        match sensor {
            SensorType::Temperature => {
                // Temperature quality thresholds (°C)
                // Excellent: 20-24°C (comfortable indoor range)
                // Good: 18-26°C (acceptable range)
                // Poor: 15-28°C (uncomfortable but tolerable)
                // Bad: Outside these ranges
                if (20.0..=24.0).contains(&value) {
                    Self::Excellent
                } else if (18.0..=26.0).contains(&value) {
                    Self::Good
                } else if (15.0..=28.0).contains(&value) {
                    Self::Poor
                } else {
                    Self::Bad
                }
            }
            SensorType::Humidity => {
                // Humidity quality thresholds (%)
                // Excellent: 40-60% (optimal indoor humidity)
                // Good: 30-70% (acceptable range)
                // Poor: 20-80% (uncomfortable but tolerable)
                // Bad: Outside these ranges
                if (40.0..=60.0).contains(&value) {
                    Self::Excellent
                } else if (30.0..=70.0).contains(&value) {
                    Self::Good
                } else if (20.0..=80.0).contains(&value) {
                    Self::Poor
                } else {
                    Self::Bad
                }
            }
            SensorType::Co2 => {
                // CO2 quality thresholds (ppm)
                // Excellent: 400-800 ppm (outdoor to good indoor air)
                // Good: 800-1000 ppm (acceptable indoor air)
                // Poor: 1000-1500 ppm (stuffy air, reduced concentration)
                // Bad: >1500 ppm (poor ventilation, health concerns)
                if value <= 800.0 {
                    Self::Excellent
                } else if value <= 1000.0 {
                    Self::Good
                } else if value <= 1500.0 {
                    Self::Poor
                } else {
                    Self::Bad
                }
            }
            SensorType::Lux => {
                // Light is judged for a home, not a desk: a lit room is the
                // best case, and neither a dim evening nor a dark night is a
                // problem with the room. Only direct sun counts against it.
                //   Lit living room: 20-300, office desk: 300-500,
                //   by a window in daylight: 1,000-2,000,
                //   overcast outdoors: 1,000-20,000, direct sun: 30,000+
                // Excellent: 20-2,000 lux (a lit room)
                // Good: darker than that, or brighter up to direct sun
                // Poor: over 30,000 lux (direct sun)
                const LIT_ROOM_MIN_LUX: f32 = 20.0;
                const LIT_ROOM_MAX_LUX: f32 = 2_000.0;
                const DIRECT_SUN_MIN_LUX: f32 = 30_000.0;
                if (LIT_ROOM_MIN_LUX..=LIT_ROOM_MAX_LUX).contains(&value) {
                    Self::Excellent
                } else if value > DIRECT_SUN_MIN_LUX {
                    Self::Poor
                } else {
                    Self::Good
                }
            }
            SensorType::Pressure => {
                // Pressure quality thresholds (hPa)
                // Standard sea-level pressure is 1013.25 hPa.
                // Excellent: 1013 ± 10 hPa (near standard atmosphere)
                // Good: 1013 ± 30 hPa (normal barometric variation)
                // Poor: 1013 ± 50 hPa (significant weather system)
                // Bad: outside ± 50 hPa (extreme or sensor error)
                const STANDARD_PRESSURE_HPA: f32 = 1013.25;
                let deviation = (value - STANDARD_PRESSURE_HPA).abs();
                if deviation <= 10.0 {
                    Self::Excellent
                } else if deviation <= 30.0 {
                    Self::Good
                } else if deviation <= 50.0 {
                    Self::Poor
                } else {
                    Self::Bad
                }
            }
        }
    }

    /// Get the foreground (border/accent) color for this quality level
    pub const fn foreground_color(self) -> Rgb565 {
        match self {
            Self::Excellent => COLOR_EXCELLENT_FOREGROUND,
            Self::Good => COLOR_GOOD_FOREGROUND,
            Self::Poor => COLOR_POOR_FOREGROUND,
            Self::Bad => COLOR_BAD_FOREGROUND,
        }
    }

    /// Get the background color for this quality level
    pub const fn background_color(self) -> Rgb565 {
        match self {
            Self::Excellent => COLOR_EXCELLENT_BACKGROUND,
            Self::Good => COLOR_GOOD_BACKGROUND,
            Self::Poor => COLOR_POOR_BACKGROUND,
            Self::Bad => COLOR_BAD_BACKGROUND,
        }
    }

    /// Get the display label for this quality level
    pub const fn label(self) -> &'static str {
        match self {
            Self::Excellent => "Excellent",
            Self::Good => "Good",
            Self::Poor => "Poor",
            Self::Bad => "Bad",
        }
    }

    /// Short label for compact display (e.g. quality pills)
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Excellent => "Excl",
            Self::Good => "Good",
            Self::Poor => "Poor",
            Self::Bad => "Bad",
        }
    }

    /// Sort key for ordering worst-first (Bad=0, Poor=1, Good=2, Excellent=3)
    pub const fn sort_key(self) -> u8 {
        match self {
            Self::Bad => 0,
            Self::Poor => 1,
            Self::Good => 2,
            Self::Excellent => 3,
        }
    }

    /// Return the worst (most severe) quality level from a slice
    pub fn worst(levels: &[QualityLevel]) -> QualityLevel {
        levels
            .iter()
            .copied()
            .min_by_key(|q| q.sort_key())
            .unwrap_or(QualityLevel::Good)
    }

    /// Banner status text for the overall quality
    pub const fn status_text(self) -> &'static str {
        match self {
            Self::Excellent => "ALL GOOD",
            Self::Good => "ALL GOOD",
            Self::Poor => "NEEDS ATTENTION",
            Self::Bad => "CRITICAL",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lit_room_is_the_best_light() {
        assert_eq!(
            QualityLevel::assess(SensorType::Lux, 28.0),
            QualityLevel::Excellent
        );
        assert_eq!(
            QualityLevel::assess(SensorType::Lux, 400.0),
            QualityLevel::Excellent
        );
    }

    #[test]
    fn a_dark_room_is_not_a_problem() {
        assert_eq!(
            QualityLevel::assess(SensorType::Lux, 0.0),
            QualityLevel::Good
        );
        assert_eq!(
            QualityLevel::assess(SensorType::Lux, 6.0),
            QualityLevel::Good
        );
    }

    #[test]
    fn daylight_is_good_and_only_direct_sun_is_poor() {
        assert_eq!(
            QualityLevel::assess(SensorType::Lux, 10_000.0),
            QualityLevel::Good
        );
        assert_eq!(
            QualityLevel::assess(SensorType::Lux, 60_000.0),
            QualityLevel::Poor
        );
    }
}
