//! The home face: every reading at once.
//!
//! Laid out like a watch face with complications. A hub in the middle gives
//! the verdict on the air; around it sit six round complications, one per
//! sensor and one for the device itself. On a round panel they form a
//! honeycomb that fills the glass; on a rectangular one, two rows.
//!
//! Touch: a sensor's complication opens its dial, the device complication
//! opens settings, the hub opens the dial of the sensor behind the verdict.

use core::fmt::Write;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use heapless::String;

use super::complication::Complication;
use super::face_layout::{FaceLayout, SYSTEM_SLOT};
use super::gauge::{filled_sweep, fraction, shown_unit, shown_value};
use super::verdict::Verdict;
use crate::config::TemperatureUnit;
use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::page::Page;
use crate::power::BatteryStatus;
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::ui::core::{Action, PageEvent, PageId, SensorData, TouchEvent};
use crate::ui::gfx::{CENTERED, Canvas, fill_circle, fill_rounded_rect};
use crate::ui::kit::{Look, draw_chip, draw_more_dots};
use crate::ui::reading::write_reading;
use crate::ui::styling::colors::GRAY;
use crate::ui::styling::{
    COLOR_BACKGROUND, COLOR_BAD_FOREGROUND, COLOR_FOREGROUND, LIGHT_GRAY, WHITE,
};

/// Label of the device complication.
const SYSTEM_LABEL: &str = "Menu";
/// Radius of each dot of the "more" glyph in the device complication.
const MENU_DOT_REF_PX: u32 = 5;
const MENU_MIN_DOT_PX: u32 = 2;

/// Clear space between the hub disc and the complications around it.
const HUB_INSET_REF_PX: u32 = 12;
/// Half the distance between the hub's two lines of text.
const HUB_LINE_OFFSET_REF_PX: i32 = 15;

const HUB_WAITING: &str = "Starting";
const HUB_MISSING: &str = "Missing";

/// Battery glyph next to the charge, at the reference panel.
const BATTERY_WIDTH_REF_PX: u32 = 26;
const BATTERY_HEIGHT_REF_PX: u32 = 14;
const BATTERY_MIN_WIDTH_PX: u32 = 12;
const BATTERY_MIN_HEIGHT_PX: u32 = 7;
/// Gap between the battery glyph and the charge text.
const BATTERY_GAP_REF_PX: u32 = 6;
/// Thickness of the battery glyph's shell.
const BATTERY_SHELL_PX: u32 = 2;
const FULL_CHARGE_PERCENT: u32 = 100;

type Text = String<16>;

/// Home page: all five readings as complications around a verdict.
pub struct FacePage {
    look: Look,
    layout: FaceLayout,
    latest: Option<SensorData>,
    temperature_unit: TemperatureUnit,
    battery: Option<BatteryStatus>,
    dirty: bool,
}

impl FacePage {
    pub fn new(profile: DisplayProfile) -> Self {
        let look = Look::new(profile);
        Self {
            look,
            layout: FaceLayout::for_look(&look),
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

    fn verdict(&self) -> Verdict {
        Verdict::of(self.latest.as_ref())
    }

    fn value_of(&self, sensor: SensorType) -> Option<f32> {
        self.latest
            .as_ref()
            .and_then(|data| sensor.value_from(data))
    }

    /// Fractional digits of a reading on the face. Pressure drops its
    /// decimal so every reading is at most four characters.
    const fn precision(sensor: SensorType) -> usize {
        match sensor {
            SensorType::Pressure => 0,
            _ => sensor.log_precision(),
        }
    }

    fn slot(&self, index: usize) -> (Point, u32) {
        (self.layout.slots[index], self.layout.slot_radius_px)
    }

    fn draw_sensor<D: Canvas>(&self, display: &mut D, index: usize, sensor: SensorType) {
        let value = self.value_of(sensor);
        let shown = value.map(|value| shown_value(sensor, value, self.temperature_unit));
        let mut text = Text::new();
        let _ = write_reading(&mut text, shown, Self::precision(sensor));

        let gauge = value.map(|value| {
            let accent = QualityLevel::assess(sensor, value).foreground_color();
            (accent, filled_sweep(fraction(sensor, value)))
        });
        let (center, radius_px) = self.slot(index);
        Complication {
            center,
            radius_px,
            value: &text,
            detail: shown_unit(sensor, self.temperature_unit),
            label: sensor.short_name(),
            gauge,
        }
        .draw(display, &self.look);
    }

    /// The device complication: a "more" glyph, with the battery charge as
    /// its ring when a battery is connected.
    fn draw_system<D: Canvas>(&self, display: &mut D) {
        let (center, radius_px) = self.slot(SYSTEM_SLOT);
        let gauge = self.battery.map(|battery| {
            let color = if battery.is_low() {
                COLOR_BAD_FOREGROUND
            } else {
                GRAY
            };
            let charge = f32::from(battery.percent) / FULL_CHARGE_PERCENT as f32;
            (color, filled_sweep(charge))
        });
        let complication = Complication {
            center,
            radius_px,
            value: "",
            detail: "",
            label: SYSTEM_LABEL,
            // Without a battery the ring is still a live control, not an
            // inactive reading, so it keeps a quiet full track.
            gauge: gauge.or(Some((GRAY, 0))),
        };
        complication.draw(display, &self.look);

        let dot = self.look.px(MENU_DOT_REF_PX).max(MENU_MIN_DOT_PX);
        draw_more_dots(display, complication.value_center(), dot, WHITE);
        if let Some(battery) = self.battery {
            self.draw_battery(display, complication.detail_center(), battery);
        }
    }

    /// A battery glyph filled to the charge, followed by the percentage.
    fn draw_battery<D: Canvas>(&self, display: &mut D, center: Point, battery: BatteryStatus) {
        let look = &self.look;
        let font = look.type_scale.caption;
        let mut text = Text::new();
        let _ = write!(text, "{}%", battery.percent);

        let width = look.px(BATTERY_WIDTH_REF_PX).max(BATTERY_MIN_WIDTH_PX);
        let height = look.px(BATTERY_HEIGHT_REF_PX).max(BATTERY_MIN_HEIGHT_PX);
        let gap = look.px(BATTERY_GAP_REF_PX);
        let total = width + gap + font.text_width(&text);
        let left = center.x - total as i32 / 2;
        let color = if battery.is_low() {
            COLOR_BAD_FOREGROUND
        } else {
            LIGHT_GRAY
        };

        let shell = Rectangle::new(
            Point::new(left, center.y - height as i32 / 2),
            Size::new(width, height),
        );
        fill_rounded_rect(display, shell, height / 4, color);
        let inner = Rectangle::new(
            shell.top_left + Point::new(BATTERY_SHELL_PX as i32, BATTERY_SHELL_PX as i32),
            Size::new(
                width.saturating_sub(2 * BATTERY_SHELL_PX),
                height.saturating_sub(2 * BATTERY_SHELL_PX),
            ),
        );
        fill_rounded_rect(display, inner, 0, COLOR_BACKGROUND);
        let charge_width = inner.size.width * u32::from(battery.percent).min(FULL_CHARGE_PERCENT)
            / FULL_CHARGE_PERCENT;
        let charge = Rectangle::new(inner.top_left, Size::new(charge_width, inner.size.height));
        fill_rounded_rect(display, charge, 0, color);

        let text_center = Point::new(
            left + (width + gap) as i32 + font.text_width(&text) as i32 / 2,
            center.y,
        );
        font.draw(display, &text, text_center, CENTERED, color);
    }

    /// Fill, headline and second line of the hub for a verdict.
    fn hub_content(verdict: Verdict) -> (Rgb565, Rgb565, &'static str, Text) {
        let mut second = Text::new();
        match verdict {
            Verdict::Waiting => (COLOR_FOREGROUND, LIGHT_GRAY, HUB_WAITING, second),
            Verdict::Missing(count) => {
                let noun = if count == 1 { "sensor" } else { "sensors" };
                let _ = write!(second, "{count} {noun}");
                (COLOR_FOREGROUND, LIGHT_GRAY, HUB_MISSING, second)
            }
            Verdict::Level { level, driver } => {
                // Name the cause only when there is something to act on.
                if matches!(level, QualityLevel::Poor | QualityLevel::Bad) {
                    let _ = second.push_str(driver.short_name());
                }
                (
                    level.foreground_color(),
                    COLOR_BACKGROUND,
                    level.label(),
                    second,
                )
            }
        }
    }

    fn draw_hub<D: Canvas>(&self, display: &mut D) {
        let (fill, text_color, headline, second) = Self::hub_content(self.verdict());
        let type_scale = self.look.type_scale;
        let center = self.layout.hub;

        let Some(hub_radius) = self.layout.hub_radius_px else {
            // No room for a disc between two rows: a chip carries the verdict.
            draw_chip(
                display,
                center,
                headline,
                type_scale.strong,
                text_color,
                fill,
            );
            return;
        };

        let radius = hub_radius.saturating_sub(self.look.px(HUB_INSET_REF_PX));
        fill_circle(display, center, radius, fill);
        if second.is_empty() {
            type_scale
                .strong
                .draw(display, headline, center, CENTERED, text_color);
            return;
        }
        let offset = self.look.offset(HUB_LINE_OFFSET_REF_PX);
        type_scale.strong.draw(
            display,
            headline,
            Point::new(center.x, center.y - offset),
            CENTERED,
            text_color,
        );
        type_scale.caption.draw(
            display,
            &second,
            Point::new(center.x, center.y + offset),
            CENTERED,
            text_color,
        );
    }

    /// Where a press on the hub leads: the sensor behind the verdict, or the
    /// diagnostics page when sensors are silent.
    fn hub_target(&self) -> Option<PageId> {
        match self.verdict() {
            Verdict::Waiting => None,
            Verdict::Missing(_) => Some(PageId::Diagnostics),
            Verdict::Level { driver, .. } => Some(PageId::Dial(driver)),
        }
    }

    fn target_at(&self, point: Point) -> Option<PageId> {
        if let Some(index) = self.layout.slot_at(point) {
            return Some(match SensorType::ALL.get(index) {
                Some(sensor) => PageId::Dial(*sensor),
                None => PageId::Settings,
            });
        }
        if self.layout.hub_contains(point) {
            return self.hub_target();
        }
        None
    }
}

impl Page for FacePage {
    fn id(&self) -> PageId {
        PageId::Home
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
        self.target_at(point.to_point()).map(Action::NavigateToPage)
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
        display.clear(COLOR_BACKGROUND)?;
        for (index, sensor) in SensorType::ALL.iter().enumerate() {
            self.draw_sensor(display, index, *sensor);
        }
        self.draw_system(display);
        self.draw_hub(display);
        Ok(())
    }

    fn bounds(&self) -> Rectangle {
        self.look.profile.bounds()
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
    use crate::framebuffer::FrameBuffer;
    use crate::ui::core::TouchPoint;
    use crate::ui::styling::COLOR_EXCELLENT_FOREGROUND;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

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

    fn page_with(profile: DisplayProfile, data: SensorData) -> FacePage {
        let mut page = FacePage::new(profile);
        page.on_event(&PageEvent::SensorUpdate(data));
        page
    }

    fn press(point: Point) -> TouchEvent {
        TouchEvent::Press(TouchPoint::new(point.x as u16, point.y as u16))
    }

    #[test]
    fn each_sensor_complication_opens_that_sensors_dial() {
        for profile in PROFILES {
            let mut page = page_with(profile, clean_air());
            for (index, sensor) in SensorType::ALL.iter().enumerate() {
                let center = page.layout.slots[index];
                assert_eq!(
                    page.handle_touch(press(center)),
                    Some(Action::NavigateToPage(PageId::Dial(*sensor))),
                    "{profile:?}"
                );
            }
            let system = page.layout.slots[SYSTEM_SLOT];
            assert_eq!(
                page.handle_touch(press(system)),
                Some(Action::NavigateToPage(PageId::Settings))
            );
        }
    }

    #[test]
    fn the_hub_opens_the_sensor_behind_the_verdict() {
        let mut data = clean_air();
        data.co2 = Some(5000.0);
        let mut page = page_with(DisplayProfile::ROUND_466, data);
        let hub = page.layout.hub;
        assert_eq!(
            page.handle_touch(press(hub)),
            Some(Action::NavigateToPage(PageId::Dial(SensorType::Co2)))
        );
    }

    #[test]
    fn no_verdict_is_given_while_a_sensor_is_missing() {
        let mut data = clean_air();
        data.lux = None;
        let (fill, _, headline, second) = FacePage::hub_content(Verdict::of(Some(&data)));
        assert_eq!(headline, HUB_MISSING);
        assert_eq!(second.as_str(), "1 sensor");
        assert_eq!(fill, COLOR_FOREGROUND);
        for level in [
            QualityLevel::Excellent,
            QualityLevel::Good,
            QualityLevel::Poor,
            QualityLevel::Bad,
        ] {
            assert_ne!(headline, level.label());
            assert_ne!(fill, level.foreground_color());
        }
    }

    #[test]
    fn the_hub_takes_the_colour_of_the_verdict() {
        let profile = DisplayProfile::ROUND_466;
        let mut page = page_with(profile, clean_air());
        let mut canvas = FrameBuffer::new(&profile);
        let _ = page.draw_page(&mut canvas);
        // Just inside the top of the hub disc, clear of its text.
        let probe = page.layout.hub - Point::new(0, 50);
        assert_eq!(canvas.pixel(probe), COLOR_EXCELLENT_FOREGROUND);
    }

    #[test]
    fn nothing_is_drawn_outside_the_glass() {
        for profile in [DisplayProfile::ROUND_466, DisplayProfile::ROUND_240] {
            let mut page = page_with(profile, clean_air());
            page.on_event(&PageEvent::BatteryUpdate(
                BatteryStatus::from_cell_millivolts(3900),
            ));
            let mut canvas = FrameBuffer::new(&profile);
            let _ = page.draw_page(&mut canvas);
            let size = profile.size();
            for y in 0..size.height as i32 {
                for x in 0..size.width as i32 {
                    let point = Point::new(x, y);
                    if !profile.is_visible(point) {
                        assert_eq!(canvas.pixel(point), COLOR_BACKGROUND, "{point:?}");
                    }
                }
            }
        }
    }

    /// The hub names the sensor behind a poor verdict on its second line;
    /// every name must fit the disc at that height.
    #[test]
    fn every_sensor_name_fits_the_hub() {
        for profile in [DisplayProfile::round(466), DisplayProfile::round(240)] {
            let page = page_with(profile, clean_air());
            let Some(hub_radius) = page.layout.hub_radius_px else {
                continue;
            };
            let look = &page.look;
            let font = look.type_scale.caption;
            let radius = hub_radius.saturating_sub(look.px(HUB_INSET_REF_PX)) as f32;
            let reach =
                look.offset(HUB_LINE_OFFSET_REF_PX) as f32 + font.line_height() as f32 / 2.0;
            let chord = 2.0 * (radius * radius - reach * reach).sqrt();
            for sensor in SensorType::ALL {
                let width = font.text_width(sensor.short_name()) as f32;
                assert!(
                    width <= chord,
                    "{} is {width} px wide, the hub has {chord} px on {profile:?}",
                    sensor.short_name()
                );
            }
        }
    }
}
