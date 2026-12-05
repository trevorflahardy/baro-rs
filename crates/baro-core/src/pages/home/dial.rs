//! Dial home page for compact and round displays.
//!
//! Shows one sensor at a time: a gauge ring that follows the bezel, the
//! current value as large as the panel allows, and the air-quality verdict.
//! Every dimension is derived from the [`DisplayProfile`], so the same page
//! fills a 240 px round panel, a larger round panel, or the centered square
//! of a rectangular one.
//!
//! Touch zones:
//! - left / right quarter: previous / next sensor
//! - bottom band: settings
//! - center: trend page for the sensor on screen

use core::fmt::Write;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::iso_8859_1::{FONT_6X10, FONT_10X20};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Arc, Circle, PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};

use crate::config::TemperatureUnit;
use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::page::Page;
use crate::power::BatteryStatus;
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::ui::core::{Action, PageEvent, PageId, SensorData, TouchEvent};
use crate::ui::reading::write_reading;
use crate::ui::scaled::{draw_scaled_text_centered, fit_text_scale};
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_BAD_FOREGROUND, COLOR_STROKE, LIGHT_GRAY, WHITE};

/// Gauge sweep in degrees; the gap sits at the bottom of the dial.
const GAUGE_SWEEP_DEG: f32 = 270.0;

/// Angle of the gauge's low end, measured clockwise from 3 o'clock.
const GAUGE_START_DEG: f32 = 135.0;

/// Gauge stroke width as a fraction of the dial diameter.
const GAUGE_STROKE_DIVISOR: u32 = 24;

/// Thinnest gauge stroke that still reads as a ring.
const GAUGE_MIN_STROKE_PX: u32 = 4;

/// Shortest sweep drawn for a non-empty gauge, so the low end stays visible.
const GAUGE_MIN_SWEEP_DEG: f32 = 4.0;

/// Widest the value text may be, as a percentage of the dial diameter.
const VALUE_MAX_WIDTH_PERCENT: u32 = 60;

/// Upper bound for the value's integer font scale.
const VALUE_MAX_SCALE: u32 = 6;

/// Vertical offsets from the dial center, in percent of the dial diameter.
const BATTERY_OFFSET_PERCENT: i32 = -36;
const NAME_OFFSET_PERCENT: i32 = -24;
const VALUE_OFFSET_PERCENT: i32 = -3;
const UNIT_OFFSET_PERCENT: i32 = 16;
const QUALITY_OFFSET_PERCENT: i32 = 26;
const PAGER_OFFSET_PERCENT: i32 = 37;

/// Pager dot diameter and spacing as fractions of the dial diameter.
const PAGER_DOT_DIVISOR: u32 = 40;
const PAGER_MIN_DOT_PX: u32 = 4;
const PAGER_SPACING_MULTIPLIER: i32 = 3;

/// Dials at least this wide use the larger caption font.
const LARGE_CAPTION_MIN_DIAMETER_PX: u32 = 300;

/// Width of the previous / next touch zones as a fraction of the diameter.
const SIDE_ZONE_DIVISOR: i32 = 4;

/// Number of sensors the dial pages through.
const SENSOR_COUNT: usize = SensorType::ALL.len();

/// Dial home page.
pub struct DialPage {
    profile: DisplayProfile,
    /// Index into [`SensorType::ALL`] of the sensor on screen.
    selected: usize,
    latest: Option<SensorData>,
    temperature_unit: TemperatureUnit,
    battery: Option<BatteryStatus>,
    dirty: bool,
}

impl DialPage {
    /// Create a dial sized for `profile`.
    pub fn new(profile: DisplayProfile) -> Self {
        Self {
            profile,
            selected: 0,
            latest: None,
            temperature_unit: TemperatureUnit::default(),
            battery: None,
            dirty: true,
        }
    }

    /// Restore the most recent readings after navigating back to this page.
    pub fn load_from_store(&mut self, store: &SensorDataStore) {
        self.latest = store.latest().copied();
        self.dirty = true;
    }

    /// The sensor currently on screen.
    pub fn selected_sensor(&self) -> SensorType {
        SensorType::ALL[self.selected % SENSOR_COUNT]
    }

    /// Show a specific sensor (used by the simulator and by tests).
    pub fn select(&mut self, sensor: SensorType) {
        if let Some(index) = SensorType::ALL.iter().position(|s| *s == sensor) {
            self.selected = index;
            self.dirty = true;
        }
    }

    fn select_next(&mut self) {
        self.selected = (self.selected + 1) % SENSOR_COUNT;
        self.dirty = true;
    }

    fn select_previous(&mut self) {
        self.selected = (self.selected + SENSOR_COUNT - 1) % SENSOR_COUNT;
        self.dirty = true;
    }

    fn diameter(&self) -> u32 {
        self.profile.diameter_px()
    }

    /// Point `percent` of the diameter below (positive) or above the center.
    fn offset_from_center(&self, percent: i32) -> Point {
        let center = self.profile.center();
        Point::new(center.x, center.y + self.diameter() as i32 * percent / 100)
    }

    fn current_value(&self) -> Option<f32> {
        self.latest
            .as_ref()
            .and_then(|data| self.selected_sensor().value_from(data))
    }

    /// Range the gauge spans for each sensor, in the sensor's native unit.
    const fn gauge_range(sensor: SensorType) -> (f32, f32) {
        match sensor {
            SensorType::Temperature => (10.0, 35.0),
            SensorType::Humidity => (0.0, 100.0),
            SensorType::Co2 => (400.0, 2000.0),
            SensorType::Lux => (0.0, 1000.0),
            SensorType::Pressure => (960.0, 1060.0),
        }
    }

    /// Position of `value` along the gauge, clamped to `0.0..=1.0`.
    fn gauge_fraction(sensor: SensorType, value: f32) -> f32 {
        let (low, high) = Self::gauge_range(sensor);
        ((value - low) / (high - low)).clamp(0.0, 1.0)
    }

    fn trend_page_id(sensor: SensorType) -> PageId {
        match sensor {
            SensorType::Temperature => PageId::TrendTemperature,
            SensorType::Humidity => PageId::TrendHumidity,
            SensorType::Co2 => PageId::TrendCo2,
            SensorType::Lux => PageId::TrendLux,
            SensorType::Pressure => PageId::TrendPressure,
        }
    }

    fn caption_style(&self, color: Rgb565) -> MonoTextStyle<'static, Rgb565> {
        if self.diameter() >= LARGE_CAPTION_MIN_DIAMETER_PX {
            MonoTextStyle::new(&FONT_10X20, color)
        } else {
            MonoTextStyle::new(&FONT_6X10, color)
        }
    }

    fn draw_caption<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        text: &str,
        offset_percent: i32,
        color: Rgb565,
    ) -> Result<(), D::Error> {
        let text_style = TextStyleBuilder::new()
            .alignment(Alignment::Center)
            .baseline(Baseline::Middle)
            .build();
        Text::with_text_style(
            text,
            self.offset_from_center(offset_percent),
            self.caption_style(color),
            text_style,
        )
        .draw(display)?;
        Ok(())
    }

    fn draw_gauge<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        quality: Option<QualityLevel>,
    ) -> Result<(), D::Error> {
        let stroke = (self.diameter() / GAUGE_STROKE_DIVISOR).max(GAUGE_MIN_STROKE_PX);
        // Keep the stroke fully inside the visible circle.
        let ring_diameter = self.diameter().saturating_sub(stroke);
        let center = self.profile.center();

        Arc::with_center(
            center,
            ring_diameter,
            GAUGE_START_DEG.deg(),
            GAUGE_SWEEP_DEG.deg(),
        )
        .into_styled(PrimitiveStyle::with_stroke(COLOR_STROKE, stroke))
        .draw(display)?;

        if let (Some(value), Some(quality)) = (self.current_value(), quality) {
            let fraction = Self::gauge_fraction(self.selected_sensor(), value);
            let sweep = (GAUGE_SWEEP_DEG * fraction).max(GAUGE_MIN_SWEEP_DEG);
            Arc::with_center(center, ring_diameter, GAUGE_START_DEG.deg(), sweep.deg())
                .into_styled(PrimitiveStyle::with_stroke(
                    quality.foreground_color(),
                    stroke,
                ))
                .draw(display)?;
        }
        Ok(())
    }

    fn draw_value<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        let sensor = self.selected_sensor();
        let shown = self.current_value().map(|value| {
            if sensor == SensorType::Temperature {
                self.temperature_unit.convert(value)
            } else {
                value
            }
        });
        // A 16-byte buffer holds any formatted reading; on overflow the
        // value is simply truncated rather than dropped. A missing reading
        // (or none yet) is the placeholder dash.
        let mut text = heapless::String::<16>::new();
        let _ = write_reading(&mut text, shown, sensor.log_precision());

        let max_width = self.diameter() * VALUE_MAX_WIDTH_PERCENT / 100;
        let scale = fit_text_scale(&text, &FONT_10X20, max_width, VALUE_MAX_SCALE);
        draw_scaled_text_centered(
            display,
            &text,
            self.offset_from_center(VALUE_OFFSET_PERCENT),
            &FONT_10X20,
            scale,
            WHITE,
        )
    }

    fn draw_pager<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        let dot = (self.diameter() / PAGER_DOT_DIVISOR).max(PAGER_MIN_DOT_PX);
        let spacing = dot as i32 * PAGER_SPACING_MULTIPLIER;
        let middle = self.offset_from_center(PAGER_OFFSET_PERCENT);
        let first_x = middle.x - spacing * (SENSOR_COUNT as i32 - 1) / 2;

        for index in 0..SENSOR_COUNT {
            let color = if index == self.selected {
                WHITE
            } else {
                COLOR_STROKE
            };
            Circle::with_center(Point::new(first_x + spacing * index as i32, middle.y), dot)
                .into_styled(PrimitiveStyle::with_fill(color))
                .draw(display)?;
        }
        Ok(())
    }

    fn draw_battery<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        let Some(battery) = self.battery else {
            return Ok(());
        };
        let mut text = heapless::String::<8>::new();
        let _ = write!(text, "{}%", battery.percent);
        let color = if battery.is_low() {
            COLOR_BAD_FOREGROUND
        } else {
            LIGHT_GRAY
        };
        self.draw_caption(display, &text, BATTERY_OFFSET_PERCENT, color)
    }
}

impl Page for DialPage {
    fn id(&self) -> PageId {
        PageId::HomeDial
    }

    fn title(&self) -> &str {
        "Home"
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        let TouchEvent::Press(point) = event else {
            return None;
        };
        let point = point.to_point();
        let center = self.profile.center();
        let side_zone = self.diameter() as i32 / SIDE_ZONE_DIVISOR;
        let pager_top = self.offset_from_center(QUALITY_OFFSET_PERCENT).y;

        if point.y > pager_top {
            return Some(Action::NavigateToPage(PageId::Settings));
        }
        if point.x < center.x - side_zone {
            self.select_previous();
            return None;
        }
        if point.x > center.x + side_zone {
            self.select_next();
            return None;
        }
        Some(Action::NavigateToPage(Self::trend_page_id(
            self.selected_sensor(),
        )))
    }

    fn update(&mut self) {}

    fn on_event(&mut self, event: &PageEvent) -> bool {
        match event {
            PageEvent::SensorUpdate(data) => {
                self.latest = Some(*data);
                self.dirty = true;
                true
            }
            PageEvent::ConfigChanged(config) => {
                if self.temperature_unit == config.temperature_unit {
                    return false;
                }
                self.temperature_unit = config.temperature_unit;
                self.dirty = true;
                true
            }
            PageEvent::BatteryUpdate(status) => {
                if self.battery == *status {
                    return false;
                }
                self.battery = *status;
                self.dirty = true;
                true
            }
            _ => false,
        }
    }

    fn draw_page<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
    ) -> Result<(), D::Error> {
        let sensor = self.selected_sensor();
        let quality = self
            .current_value()
            .map(|value| QualityLevel::assess(sensor, value));

        display.clear(COLOR_BACKGROUND)?;
        self.draw_gauge(display, quality)?;
        self.draw_battery(display)?;
        self.draw_caption(display, sensor.name(), NAME_OFFSET_PERCENT, LIGHT_GRAY)?;
        self.draw_value(display)?;

        let unit = if sensor == SensorType::Temperature {
            self.temperature_unit.unit_label()
        } else {
            sensor.unit()
        };
        self.draw_caption(display, unit, UNIT_OFFSET_PERCENT, LIGHT_GRAY)?;

        if let Some(quality) = quality {
            self.draw_caption(
                display,
                quality.label(),
                QUALITY_OFFSET_PERCENT,
                quality.foreground_color(),
            )?;
        }
        self.draw_pager(display)
    }

    fn bounds(&self) -> Rectangle {
        self.profile.bounds()
    }

    fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn mark_clean(&mut self) {
        self.dirty = false;
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::core::TouchPoint;

    fn press(x: u16, y: u16) -> TouchEvent {
        TouchEvent::Press(TouchPoint { x, y })
    }

    #[test]
    fn gauge_fraction_is_clamped() {
        assert_eq!(DialPage::gauge_fraction(SensorType::Co2, 100.0), 0.0);
        assert_eq!(DialPage::gauge_fraction(SensorType::Co2, 5000.0), 1.0);
        assert_eq!(DialPage::gauge_fraction(SensorType::Humidity, 50.0), 0.5);
    }

    #[test]
    fn side_taps_cycle_sensors_and_wrap() {
        let mut page = DialPage::new(DisplayProfile::ROUND_240);
        assert_eq!(page.selected_sensor(), SensorType::Temperature);

        assert_eq!(page.handle_touch(press(20, 120)), None);
        assert_eq!(page.selected_sensor(), SensorType::Pressure);

        assert_eq!(page.handle_touch(press(220, 120)), None);
        assert_eq!(page.selected_sensor(), SensorType::Temperature);
    }

    #[test]
    fn a_missing_reading_has_no_value_until_the_sensor_recovers() {
        let reading = |co2| {
            PageEvent::SensorUpdate(SensorData {
                temperature: Some(21.0),
                humidity: Some(45.0),
                co2,
                lux: Some(300.0),
                pressure: Some(1013.0),
                timestamp: 0,
            })
        };
        let mut page = DialPage::new(DisplayProfile::ROUND_240);
        page.select(SensorType::Co2);

        page.on_event(&reading(Some(600.0)));
        assert_eq!(page.current_value(), Some(600.0));
        page.on_event(&reading(None));
        assert_eq!(page.current_value(), None);
        page.on_event(&reading(Some(650.0)));
        assert_eq!(page.current_value(), Some(650.0));
    }

    #[test]
    fn center_tap_opens_trend_and_bottom_opens_settings() {
        let mut page = DialPage::new(DisplayProfile::ROUND_240);
        page.select(SensorType::Co2);

        assert_eq!(
            page.handle_touch(press(120, 120)),
            Some(Action::NavigateToPage(PageId::TrendCo2))
        );
        assert_eq!(
            page.handle_touch(press(120, 215)),
            Some(Action::NavigateToPage(PageId::Settings))
        );
    }
}
