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

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::config::TemperatureUnit;
use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::page::Page;
use crate::power::BatteryStatus;
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::ui::core::{Action, PageEvent, PageId, SensorData, TouchEvent};
use crate::ui::gfx::{Arc, CENTERED, Canvas, fit_font, stroke_arc};
use crate::ui::kit::{Look, draw_chip, draw_pager};
use crate::ui::reading::write_reading;
use crate::ui::styling::{
    COLOR_BACKGROUND, COLOR_BAD_FOREGROUND, COLOR_FOREGROUND, COLOR_STROKE, LIGHT_GRAY, WHITE,
};

/// The gauge is three quarters of a ring, open at the bottom.
const GAUGE_SWEEP_DECIDEGREES: i32 = 2700;
/// Where the gauge starts: lower left, clockwise from 3 o'clock.
const GAUGE_START_DECIDEGREES: i32 = 1350;
/// Smallest filled sweep, so a reading at the bottom of the range still
/// shows as a dot of colour rather than an empty track.
const GAUGE_MIN_SWEEP_DECIDEGREES: i32 = 10;

/// Gap between the gauge and the edge of the glass, at the reference panel.
const GAUGE_INSET_REF_PX: u32 = 8;
/// Gauge stroke at the reference panel.
const GAUGE_STROKE_REF_PX: u32 = 22;
const GAUGE_MIN_STROKE_PX: u32 = 6;

/// Widest the big reading may be, as a share of the panel diameter.
const VALUE_MAX_WIDTH_PERCENT: u32 = 62;

// Vertical positions, as a percentage of the diameter from the centre.
const BATTERY_OFFSET_PERCENT: i32 = -36;
const NAME_OFFSET_PERCENT: i32 = -24;
const VALUE_OFFSET_PERCENT: i32 = -3;
const UNIT_OFFSET_PERCENT: i32 = 15;
const QUALITY_OFFSET_PERCENT: i32 = 26;
const PAGER_OFFSET_PERCENT: i32 = 38;

/// Shown in place of a quality level while a sensor has no reading.
const NO_READING_LABEL: &str = "No reading";

/// Fraction of the dial, either side of centre, that opens the trend page;
/// taps further out step to the previous / next sensor.
const SIDE_ZONE_DIVISOR: i32 = 4;

const SENSOR_COUNT: usize = SensorType::ALL.len();

/// Home page for small and round panels: one reading, a gauge ring around it.
pub struct DialPage {
    profile: DisplayProfile,
    look: Look,
    selected: usize,
    latest: Option<SensorData>,
    temperature_unit: TemperatureUnit,
    battery: Option<BatteryStatus>,
    dirty: bool,
}

impl DialPage {
    pub fn new(profile: DisplayProfile) -> Self {
        Self {
            profile,
            look: Look::new(profile),
            selected: 0,
            latest: None,
            temperature_unit: TemperatureUnit::default(),
            battery: None,
            dirty: true,
        }
    }

    /// Show the most recent reading the store holds.
    pub fn load_from_store(&mut self, store: &SensorDataStore) {
        self.latest = store.latest().copied();
        self.dirty = true;
    }

    pub fn selected_sensor(&self) -> SensorType {
        SensorType::ALL[self.selected % SENSOR_COUNT]
    }

    /// Jump straight to `sensor`.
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

    fn offset_from_center(&self, percent: i32) -> Point {
        let center = self.profile.center();
        Point::new(center.x, center.y + self.diameter() as i32 * percent / 100)
    }

    fn current_value(&self) -> Option<f32> {
        self.latest
            .as_ref()
            .and_then(|data| self.selected_sensor().value_from(data))
    }

    /// Range the gauge ring spans for each sensor.
    const fn gauge_range(sensor: SensorType) -> (f32, f32) {
        match sensor {
            SensorType::Temperature => (10.0, 35.0),
            SensorType::Humidity => (0.0, 100.0),
            SensorType::Co2 => (400.0, 2000.0),
            SensorType::Lux => (0.0, 1000.0),
            SensorType::Pressure => (960.0, 1060.0),
        }
    }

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

    fn gauge_arc(&self, sweep_decidegrees: i32) -> Arc {
        let inset = self.look.px(GAUGE_INSET_REF_PX);
        Arc {
            center: self.profile.center(),
            outer_radius_px: (self.diameter() / 2).saturating_sub(inset),
            thickness_px: self.look.px(GAUGE_STROKE_REF_PX).max(GAUGE_MIN_STROKE_PX),
            start_decidegrees: GAUGE_START_DECIDEGREES,
            sweep_decidegrees,
        }
    }

    fn draw_gauge<D: Canvas>(&self, display: &mut D, quality: Option<QualityLevel>) {
        stroke_arc(
            display,
            &self.gauge_arc(GAUGE_SWEEP_DECIDEGREES),
            COLOR_STROKE,
        );

        if let (Some(value), Some(quality)) = (self.current_value(), quality) {
            let fraction = Self::gauge_fraction(self.selected_sensor(), value);
            let sweep = ((GAUGE_SWEEP_DECIDEGREES as f32 * fraction) as i32)
                .max(GAUGE_MIN_SWEEP_DECIDEGREES);
            stroke_arc(display, &self.gauge_arc(sweep), quality.foreground_color());
        }
    }

    fn draw_value<D: Canvas>(&self, display: &mut D) {
        let sensor = self.selected_sensor();
        let shown = self.current_value().map(|value| {
            if sensor == SensorType::Temperature {
                self.temperature_unit.convert(value)
            } else {
                value
            }
        });
        let mut text = heapless::String::<16>::new();
        let _ = write_reading(&mut text, shown, sensor.log_precision());

        let max_width = self.diameter() * VALUE_MAX_WIDTH_PERCENT / 100;
        let color = if shown.is_some() { WHITE } else { LIGHT_GRAY };
        if let Some(font) = fit_font(self.look.type_scale.hero, &text, max_width) {
            let anchor = self.offset_from_center(VALUE_OFFSET_PERCENT);
            font.draw(display, &text, anchor, CENTERED, color);
        }
    }

    fn draw_caption<D: Canvas>(
        &self,
        display: &mut D,
        text: &str,
        offset_percent: i32,
        color: Rgb565,
    ) {
        let anchor = self.offset_from_center(offset_percent);
        self.look
            .type_scale
            .body
            .draw(display, text, anchor, CENTERED, color);
    }

    fn draw_battery<D: Canvas>(&self, display: &mut D) {
        let Some(battery) = self.battery else {
            return;
        };
        let mut text = heapless::String::<8>::new();
        let _ = write!(text, "{}%", battery.percent);
        let color = if battery.is_low() {
            COLOR_BAD_FOREGROUND
        } else {
            LIGHT_GRAY
        };
        let anchor = self.offset_from_center(BATTERY_OFFSET_PERCENT);
        self.look
            .type_scale
            .caption
            .draw(display, &text, anchor, CENTERED, color);
    }

    fn draw_quality<D: Canvas>(&self, display: &mut D, quality: Option<QualityLevel>) {
        let center = self.offset_from_center(QUALITY_OFFSET_PERCENT);
        let font = self.look.type_scale.strong;
        match quality {
            Some(quality) => draw_chip(
                display,
                center,
                quality.label(),
                font,
                quality.foreground_color(),
                quality.background_color(),
            ),
            None => draw_chip(
                display,
                center,
                NO_READING_LABEL,
                font,
                LIGHT_GRAY,
                COLOR_FOREGROUND,
            ),
        };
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

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        let sensor = self.selected_sensor();
        let quality = self
            .current_value()
            .map(|value| QualityLevel::assess(sensor, value));

        display.clear(COLOR_BACKGROUND)?;
        self.draw_gauge(display, quality);
        self.draw_battery(display);
        self.draw_caption(display, sensor.name(), NAME_OFFSET_PERCENT, LIGHT_GRAY);
        self.draw_value(display);

        let unit = if sensor == SensorType::Temperature {
            self.temperature_unit.unit_label()
        } else {
            sensor.unit()
        };
        self.draw_caption(display, unit, UNIT_OFFSET_PERCENT, LIGHT_GRAY);
        self.draw_quality(display, quality);

        let pager = self.offset_from_center(PAGER_OFFSET_PERCENT);
        draw_pager(display, &self.look, pager, SENSOR_COUNT, self.selected);
        Ok(())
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
