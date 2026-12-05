//! Size-adaptive text choices for the trend page.
//!
//! The page keeps its full wording whenever it fits; on narrow panels the
//! header falls back to shorter titles / quality labels and each statistic is
//! stacked as a label line over a value line. Every choice is driven by the
//! measured text width, so the same rules serve any panel.

extern crate alloc;
use alloc::format;
use alloc::string::String;

use crate::metrics::QualityLevel;
use crate::sensors::SensorType;
use crate::storage::TimeWindow;
use crate::ui::FONT_6X10_CHAR_WIDTH_PX;
use crate::ui::reading::write_reading;

/// Width of `text` in the 6x10 font the header and stats use.
pub(super) fn text_width_px(text: &str) -> u32 {
    text.chars().count() as u32 * FONT_6X10_CHAR_WIDTH_PX
}

/// Title and quality label chosen for the header.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct HeaderText {
    pub(super) title: String,
    pub(super) quality: &'static str,
}

/// Pick the most descriptive title / quality label pair that fits.
///
/// `title_width_for` returns the room left for the title once a pill holding
/// the given quality label is placed. Titles are tried from most to least
/// descriptive; for each, the full quality label is preferred over the short
/// one. If nothing fits, the shortest pair is returned.
pub(super) fn choose_header_text(
    sensor: SensorType,
    window: TimeWindow,
    quality: QualityLevel,
    title_width_for: impl Fn(&str) -> u32,
) -> HeaderText {
    let titles = [
        format!("{} - {}", sensor.name(), window.label()),
        format!("{} - {}", sensor.short_name(), window.label()),
        String::from(sensor.short_name()),
    ];
    let labels = [quality.label(), quality.short_label()];

    for title in &titles {
        for label in labels {
            if text_width_px(title) <= title_width_for(label) {
                return HeaderText {
                    title: title.clone(),
                    quality: label,
                };
            }
        }
    }
    HeaderText {
        title: String::from(sensor.short_name()),
        quality: quality.short_label(),
    }
}

/// How one statistic is laid out inside its column.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum StatText {
    /// One line, e.g. `"Avg: 20.7°C"`.
    Inline(String),
    /// A label line over a value line, e.g. `"Avg"` / `"20.7°C"`.
    Stacked { label: String, value: String },
}

/// Fractional digits of a statistic in the rectangular stats bar.
const STAT_PRECISION: usize = 1;

/// `value` and `unit`, or only the missing placeholder, and the value alone.
fn value_texts(value: Option<f32>, precision: usize, unit: &str) -> (String, String) {
    let mut bare = String::new();
    let _ = write_reading(&mut bare, value, precision);
    let with_unit = if value.is_some() {
        format!("{bare}{unit}")
    } else {
        bare.clone()
    };
    (with_unit, bare)
}

/// Lay out one statistic in a column `column_width_px` wide.
///
/// The value keeps its unit when the unit fits on the value line; a missing
/// value is the placeholder dash.
pub(super) fn stat_text(
    label: &str,
    value: Option<f32>,
    unit: &str,
    column_width_px: u32,
) -> StatText {
    let (with_unit, bare) = value_texts(value, STAT_PRECISION, unit);
    let inline = format!("{label}: {with_unit}");
    if text_width_px(&inline) <= column_width_px {
        return StatText::Inline(inline);
    }
    let value = if text_width_px(&with_unit) <= column_width_px {
        with_unit
    } else {
        bare
    };
    StatText::Stacked {
        label: String::from(label),
        value,
    }
}

/// Value line of a stacked statistic in a column `column_width_px` wide, set
/// in a font advancing `glyph_advance_px` per character. The unit is dropped
/// when it does not fit; a missing value is the placeholder dash.
pub(super) fn stacked_stat_value(
    value: Option<f32>,
    precision: usize,
    unit: &str,
    column_width_px: u32,
    glyph_advance_px: u32,
) -> String {
    let (with_unit, bare) = value_texts(value, precision, unit);
    if with_unit.chars().count() as u32 * glyph_advance_px <= column_width_px {
        with_unit
    } else {
        bare
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_header_keeps_full_text() {
        let text = choose_header_text(
            SensorType::Temperature,
            TimeWindow::FiveMinutes,
            QualityLevel::Excellent,
            |_| 200,
        );
        assert_eq!(text.title, "Temperature - 5m");
        assert_eq!(text.quality, "Excellent");
    }

    #[test]
    fn narrow_header_prefers_short_pill_over_short_title() {
        // Room for the title: 58 px beside the full pill, 88 px beside the short one.
        let room = |label: &str| if label == "Excellent" { 58 } else { 88 };
        let text = choose_header_text(
            SensorType::Humidity,
            TimeWindow::OneHour,
            QualityLevel::Excellent,
            room,
        );
        assert_eq!(text.title, "Humidity - 1h");
        assert_eq!(text.quality, "Excl");
    }

    #[test]
    fn header_falls_back_to_shortest_pair() {
        let text = choose_header_text(
            SensorType::Pressure,
            TimeWindow::OneHour,
            QualityLevel::Good,
            |_| 0,
        );
        assert_eq!(text.title, "Pres");
        assert_eq!(text.quality, "Good");
    }

    #[test]
    fn stats_stack_when_too_wide() {
        assert_eq!(
            stat_text("Avg", Some(20.7), "C", 100),
            StatText::Inline(String::from("Avg: 20.7C"))
        );
        assert_eq!(
            stat_text("Max", Some(1012.4), "hPa", 56),
            StatText::Stacked {
                label: String::from("Max"),
                value: String::from("1012.4hPa"),
            }
        );
        assert_eq!(
            stat_text("Max", Some(1012.4), "hPa", 40),
            StatText::Stacked {
                label: String::from("Max"),
                value: String::from("1012.4"),
            }
        );
    }

    #[test]
    fn missing_stats_are_a_dash_without_a_unit() {
        assert_eq!(
            stat_text("Avg", None, "ppm", 100),
            StatText::Inline(String::from("Avg: --"))
        );
        assert_eq!(stacked_stat_value(None, 0, "ppm", 50, 6), "--");
    }

    #[test]
    fn stacked_value_drops_the_unit_when_narrow() {
        const ADVANCE_PX: u32 = 6;
        assert_eq!(
            stacked_stat_value(Some(50.46), 1, "%", 60, ADVANCE_PX),
            "50.5%"
        );
        assert_eq!(
            stacked_stat_value(Some(1006.84), 1, "hPa", 50, ADVANCE_PX),
            "1006.8"
        );
        assert_eq!(
            stacked_stat_value(Some(708.0), 0, "ppm", 50, ADVANCE_PX),
            "708ppm"
        );
    }
}
