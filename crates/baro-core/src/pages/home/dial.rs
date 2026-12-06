//! Dial: one sensor, as large as the panel allows.
//!
//! A gauge ring follows the bezel, with the reading, its unit and the
//! verdict inside it. The ring's opening at the bottom holds a curved row of
//! dots, one per sensor.
//!
//! Touch:
//! - swipe left / right, or tap the left / right quarter: next / previous
//!   sensor
//! - tap the top band: back to the face
//! - tap the middle: trend page for the sensor on screen

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use super::gauge::{
    GAUGE_START_DECIDEGREES, GAUGE_SWEEP_DECIDEGREES, filled_sweep, fraction, shown_unit,
    shown_value,
};
use crate::config::TemperatureUnit;
use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::page::Page;
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::ui::core::{Action, PageEvent, PageId, SensorData, TouchEvent};
use crate::ui::gfx::trig::{TRIG_SHIFT, sin_cos};
use crate::ui::gfx::{Arc, CENTERED, Canvas, dim, fill_circle, fit_font, stroke_arc};
use crate::ui::kit::{Look, draw_back_chevron, draw_chip};
use crate::ui::reading::write_reading;
use crate::ui::styling::colors::{GRAY, STATUS_TINT_ALPHA};
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND, COLOR_STROKE, LIGHT_GRAY, WHITE};

/// Gap between the gauge and the edge of the glass, at the reference panel.
const GAUGE_INSET_REF_PX: u32 = 8;
/// Gauge stroke at the reference panel.
const GAUGE_STROKE_REF_PX: u32 = 22;
const GAUGE_MIN_STROKE_PX: u32 = 6;

/// Widest the big reading may be, as a share of the panel diameter.
const VALUE_MAX_WIDTH_PERCENT: u32 = 62;

// Vertical positions, as a percentage of the diameter from the centre.
const BACK_OFFSET_PERCENT: i32 = -37;
const NAME_OFFSET_PERCENT: i32 = -24;
const VALUE_OFFSET_PERCENT: i32 = -3;
const UNIT_OFFSET_PERCENT: i32 = 15;
const QUALITY_OFFSET_PERCENT: i32 = 27;
const PERCENT: i32 = 100;

/// Height of the back chevron at the reference panel.
const BACK_CHEVRON_REF_PX: u32 = 22;
const BACK_CHEVRON_MIN_PX: u32 = 10;

/// Bottom of the gauge's opening, clockwise from 3 o'clock.
const PAGER_CENTER_DECIDEGREES: i32 = 900;
/// Angle between neighbouring pager dots.
const PAGER_STEP_DECIDEGREES: i32 = 85;
const PAGER_DOT_REF_PX: u32 = 5;
const PAGER_SELECTED_DOT_REF_PX: u32 = 8;
const PAGER_MIN_DOT_PX: u32 = 2;

/// Shown in place of a quality level while a sensor has no reading.
const NO_READING_LABEL: &str = "No reading";

/// Fraction of the dial, either side of centre, that opens the trend page;
/// taps further out step to the previous / next sensor.
const SIDE_ZONE_DIVISOR: i32 = 4;
/// Horizontal travel that makes a touch a swipe, at the reference panel.
const SWIPE_MIN_TRAVEL_REF_PX: u32 = 48;

const SENSOR_COUNT: usize = SensorType::ALL.len();

/// One reading with a gauge ring around it.
pub struct DialPage {
    profile: DisplayProfile,
    look: Look,
    selected: usize,
    latest: Option<SensorData>,
    temperature_unit: TemperatureUnit,
    /// Where the touch in progress started.
    press: Option<Point>,
    dirty: bool,
}

impl DialPage {
    /// A dial showing `sensor`.
    pub fn new(profile: DisplayProfile, sensor: SensorType) -> Self {
        let selected = SensorType::ALL
            .iter()
            .position(|candidate| *candidate == sensor)
            .unwrap_or(0);
        Self {
            profile,
            look: Look::new(profile),
            selected,
            latest: None,
            temperature_unit: TemperatureUnit::default(),
            press: None,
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
        Point::new(
            center.x,
            center.y + self.diameter() as i32 * percent / PERCENT,
        )
    }

    fn current_value(&self) -> Option<f32> {
        self.latest
            .as_ref()
            .and_then(|data| self.selected_sensor().value_from(data))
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
        let track = self.gauge_arc(GAUGE_SWEEP_DECIDEGREES);
        let (Some(value), Some(quality)) = (self.current_value(), quality) else {
            stroke_arc(display, &track, COLOR_STROKE);
            return;
        };
        let accent = quality.foreground_color();
        stroke_arc(display, &track, dim(accent, STATUS_TINT_ALPHA));
        let sweep = filled_sweep(fraction(self.selected_sensor(), value));
        stroke_arc(display, &self.gauge_arc(sweep), accent);
    }

    fn draw_value<D: Canvas>(&self, display: &mut D) {
        let sensor = self.selected_sensor();
        let shown = self
            .current_value()
            .map(|value| shown_value(sensor, value, self.temperature_unit));
        let mut text = heapless::String::<16>::new();
        let _ = write_reading(&mut text, shown, sensor.log_precision());

        let max_width = self.diameter() * VALUE_MAX_WIDTH_PERCENT / PERCENT as u32;
        let color = if shown.is_some() { WHITE } else { GRAY };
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

    fn draw_back<D: Canvas>(&self, display: &mut D) {
        let size = self.look.px(BACK_CHEVRON_REF_PX).max(BACK_CHEVRON_MIN_PX);
        let center = self.offset_from_center(BACK_OFFSET_PERCENT);
        draw_back_chevron(display, &self.look, center, size, LIGHT_GRAY);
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

    /// Centre of pager dot `index`, on the gauge's circle inside its opening,
    /// running left to right.
    fn pager_dot_center(&self, index: usize) -> Point {
        let arc = self.gauge_arc(0);
        let radius = (arc.outer_radius_px - arc.thickness_px / 2) as i32;
        let steps_from_middle = index as i32 * 2 - (SENSOR_COUNT as i32 - 1);
        let decidegrees = PAGER_CENTER_DECIDEGREES - steps_from_middle * PAGER_STEP_DECIDEGREES / 2;
        let (sin, cos) = sin_cos(decidegrees);
        arc.center + Point::new((radius * cos) >> TRIG_SHIFT, (radius * sin) >> TRIG_SHIFT)
    }

    fn draw_pager<D: Canvas>(&self, display: &mut D) {
        let dot = self.look.px(PAGER_DOT_REF_PX).max(PAGER_MIN_DOT_PX);
        let selected_dot = self
            .look
            .px(PAGER_SELECTED_DOT_REF_PX)
            .max(PAGER_MIN_DOT_PX + 1);
        for index in 0..SENSOR_COUNT {
            let (radius, color) = if index == self.selected {
                (selected_dot, WHITE)
            } else {
                (dot, GRAY)
            };
            fill_circle(display, self.pager_dot_center(index), radius, color);
        }
    }

    /// Bottom of the band at the top of the dial that goes back.
    fn back_zone_bottom(&self) -> i32 {
        self.look.content_top()
    }

    /// What a finished touch from `start` to `end` does.
    fn finish_touch(&mut self, start: Point, end: Point) -> Option<Action> {
        let travel = end - start;
        let swipe_min = self.look.px(SWIPE_MIN_TRAVEL_REF_PX) as i32;
        if travel.x.abs() >= swipe_min && travel.x.abs() > travel.y.abs() {
            // The content follows the finger: swiping left brings the next
            // sensor in from the right.
            if travel.x < 0 {
                self.select_next();
            } else {
                self.select_previous();
            }
            return None;
        }

        let center = self.profile.center();
        let side_zone = self.diameter() as i32 / SIDE_ZONE_DIVISOR;
        if start.y < self.back_zone_bottom() {
            return Some(Action::GoBack);
        }
        if start.x < center.x - side_zone {
            self.select_previous();
            return None;
        }
        if start.x > center.x + side_zone {
            self.select_next();
            return None;
        }
        Some(Action::NavigateToPage(PageId::Trend(
            self.selected_sensor(),
        )))
    }
}

impl Page for DialPage {
    fn id(&self) -> PageId {
        PageId::Dial(self.selected_sensor())
    }

    fn title(&self) -> &str {
        self.selected_sensor().name()
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    /// A touch acts when it is released, so a swipe is not also a tap.
    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        match event {
            TouchEvent::Press(point) => {
                self.press = Some(point.to_point());
                None
            }
            TouchEvent::Drag(_) => None,
            TouchEvent::Release(point) => {
                let start = self.press.take()?;
                self.finish_touch(start, point.to_point())
            }
        }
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
        self.draw_back(display);
        self.draw_caption(display, sensor.name(), NAME_OFFSET_PERCENT, LIGHT_GRAY);
        self.draw_value(display);
        let unit = shown_unit(sensor, self.temperature_unit);
        self.draw_caption(display, unit, UNIT_OFFSET_PERCENT, LIGHT_GRAY);
        self.draw_quality(display, quality);
        self.draw_pager(display);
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

    const PROFILE: DisplayProfile = DisplayProfile::ROUND_466;

    fn dial() -> DialPage {
        DialPage::new(PROFILE, SensorType::Temperature)
    }

    fn at(x: i32, y: i32) -> TouchPoint {
        TouchPoint::new(x as u16, y as u16)
    }

    fn tap(page: &mut DialPage, x: i32, y: i32) -> Option<Action> {
        assert_eq!(page.handle_touch(TouchEvent::Press(at(x, y))), None);
        page.handle_touch(TouchEvent::Release(at(x, y)))
    }

    fn swipe(page: &mut DialPage, from_x: i32, to_x: i32) -> Option<Action> {
        let y = PROFILE.center().y;
        assert_eq!(page.handle_touch(TouchEvent::Press(at(from_x, y))), None);
        assert_eq!(page.handle_touch(TouchEvent::Drag(at(to_x, y))), None);
        page.handle_touch(TouchEvent::Release(at(to_x, y)))
    }

    #[test]
    fn a_dial_opens_on_the_sensor_asked_for() {
        let page = DialPage::new(PROFILE, SensorType::Lux);
        assert_eq!(page.selected_sensor(), SensorType::Lux);
        assert_eq!(page.id(), PageId::Dial(SensorType::Lux));
    }

    #[test]
    fn side_taps_step_through_the_sensors_and_wrap() {
        let mut page = dial();
        assert_eq!(tap(&mut page, 40, 233), None);
        assert_eq!(page.selected_sensor(), SensorType::Pressure);
        assert_eq!(tap(&mut page, 426, 233), None);
        assert_eq!(page.selected_sensor(), SensorType::Temperature);
    }

    #[test]
    fn swiping_left_shows_the_next_sensor_and_right_the_previous() {
        let mut page = dial();
        assert_eq!(swipe(&mut page, 300, 180), None);
        assert_eq!(page.selected_sensor(), SensorType::Humidity);
        assert_eq!(swipe(&mut page, 180, 300), None);
        assert_eq!(page.selected_sensor(), SensorType::Temperature);
    }

    #[test]
    fn a_swipe_across_the_middle_is_not_a_tap() {
        let mut page = dial();
        // Starts and ends in the zone that would open the trend page.
        assert_eq!(swipe(&mut page, 280, 200), None);
        assert_eq!(page.selected_sensor(), SensorType::Humidity);
    }

    #[test]
    fn nothing_happens_until_the_touch_is_released() {
        let mut page = dial();
        page.mark_clean();
        assert_eq!(page.handle_touch(TouchEvent::Press(at(40, 233))), None);
        assert!(!page.is_dirty());
        assert_eq!(page.selected_sensor(), SensorType::Temperature);
    }

    #[test]
    fn a_release_without_a_press_is_ignored() {
        let mut page = dial();
        assert_eq!(page.handle_touch(TouchEvent::Release(at(233, 233))), None);
        assert_eq!(page.selected_sensor(), SensorType::Temperature);
    }

    #[test]
    fn the_middle_opens_the_trend_and_the_top_goes_back() {
        let mut page = DialPage::new(PROFILE, SensorType::Co2);
        assert_eq!(
            tap(&mut page, 233, 233),
            Some(Action::NavigateToPage(PageId::Trend(SensorType::Co2)))
        );
        assert_eq!(tap(&mut page, 233, 60), Some(Action::GoBack));
    }

    #[test]
    fn pager_dots_run_left_to_right_inside_the_glass() {
        for profile in [
            DisplayProfile::ROUND_466,
            DisplayProfile::ROUND_240,
            DisplayProfile::rectangular(320, 240),
        ] {
            let page = DialPage::new(profile, SensorType::Temperature);
            let mut previous_x = i32::MIN;
            for index in 0..SENSOR_COUNT {
                let dot = page.pager_dot_center(index);
                assert!(dot.x > previous_x, "{profile:?}");
                assert!(dot.y > profile.center().y, "{profile:?}");
                assert!(profile.bounds().contains(dot), "{profile:?}");
                previous_x = dot.x;
            }
        }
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
        let mut page = DialPage::new(PROFILE, SensorType::Co2);
        page.on_event(&reading(None));
        assert_eq!(page.current_value(), None);
        page.on_event(&reading(Some(700.0)));
        assert_eq!(page.current_value(), Some(700.0));
    }
}
