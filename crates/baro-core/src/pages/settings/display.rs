//! Display settings: the temperature unit.
//!
//! A two-way choice, shown as a segmented control: a pill track with the
//! chosen half filled.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::config::TemperatureUnit;
use crate::display_profile::DisplayProfile;
use crate::pages::page::Page;
use crate::ui::core::{Action, PageEvent, PageId, TouchEvent};
use crate::ui::gfx::{CENTERED, Canvas, fill_rounded_rect};
use crate::ui::kit::{Look, TOUCH_TARGET_REF_PX, draw_header};
use crate::ui::styling::{
    COLOR_BACKGROUND, COLOR_EXCELLENT_FOREGROUND, COLOR_FOREGROUND, LIGHT_GRAY,
};

const PAGE_TITLE: &str = "Display";
const CAPTION: &str = "Temperature";

/// The choices, in the order they are drawn.
const UNITS: [TemperatureUnit; 2] = [TemperatureUnit::Celsius, TemperatureUnit::Fahrenheit];

/// Centre of the caption, below the top of the reference panel.
const CAPTION_REF_PX: u32 = 168;
/// Distance from the caption's centre to the top of the control.
const CAPTION_TO_CONTROL_REF_PX: u32 = 30;
const CONTROL_HEIGHT_REF_PX: u32 = TOUCH_TARGET_REF_PX;
/// Clear space between the control and the edge of the glass.
const CONTROL_SIDE_MARGIN_REF_PX: u32 = 26;
/// Gap between the track and the filled half.
const SEGMENT_INSET_REF_PX: u32 = 7;
const SEGMENT_MIN_INSET_PX: u32 = 2;

/// Text on the filled half: dark on the bright accent.
const COLOR_SELECTED_TEXT: Rgb565 = Rgb565::BLACK;

/// Lets the user pick the temperature unit.
pub struct DisplaySettingsPage {
    look: Look,
    temperature_unit: TemperatureUnit,
    dirty: bool,
}

impl DisplaySettingsPage {
    pub fn new(profile: DisplayProfile, temperature_unit: TemperatureUnit) -> Self {
        Self {
            look: Look::new(profile),
            temperature_unit,
            dirty: true,
        }
    }

    fn caption_center(&self) -> Point {
        Point::new(
            self.look.profile.center().x,
            self.look.px(CAPTION_REF_PX) as i32,
        )
    }

    /// The track of the control: as wide as the glass allows at its height.
    fn control_bounds(&self) -> Rectangle {
        let top = self.caption_center().y + self.look.px(CAPTION_TO_CONTROL_REF_PX) as i32;
        self.look.profile.safe_band(
            top,
            self.look.px(CONTROL_HEIGHT_REF_PX),
            self.look.px(CONTROL_SIDE_MARGIN_REF_PX),
        )
    }

    /// Touch and fill area of one half of the control.
    fn segment_bounds(&self, index: usize) -> Rectangle {
        let control = self.control_bounds();
        let width = control.size.width / UNITS.len() as u32;
        let left = control.top_left.x + (index as u32 * width) as i32;
        Rectangle::new(
            Point::new(left, control.top_left.y),
            Size::new(width, control.size.height),
        )
    }

    fn draw_control<D: Canvas>(&self, display: &mut D) {
        let control = self.control_bounds();
        fill_rounded_rect(display, control, control.size.height / 2, COLOR_FOREGROUND);

        let inset = self.look.px(SEGMENT_INSET_REF_PX).max(SEGMENT_MIN_INSET_PX);
        for (index, unit) in UNITS.iter().enumerate() {
            let segment = self.segment_bounds(index);
            let text_color = if *unit == self.temperature_unit {
                let fill = Rectangle::new(
                    segment.top_left + Point::new(inset as i32, inset as i32),
                    Size::new(
                        segment.size.width.saturating_sub(2 * inset),
                        segment.size.height.saturating_sub(2 * inset),
                    ),
                );
                fill_rounded_rect(
                    display,
                    fill,
                    fill.size.height / 2,
                    COLOR_EXCELLENT_FOREGROUND,
                );
                COLOR_SELECTED_TEXT
            } else {
                LIGHT_GRAY
            };
            self.look.type_scale.title.draw(
                display,
                unit.unit_label(),
                segment.center(),
                CENTERED,
                text_color,
            );
        }
    }
}

impl Page for DisplaySettingsPage {
    fn id(&self) -> PageId {
        PageId::DisplaySettings
    }

    fn title(&self) -> &str {
        PAGE_TITLE
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        let TouchEvent::Press(point) = event else {
            return None;
        };
        let point = point.to_point();
        if self.look.header_zone().contains(point) {
            return Some(Action::GoBack);
        }
        let chosen = UNITS
            .iter()
            .enumerate()
            .find(|(index, _)| self.segment_bounds(*index).contains(point))
            .map(|(_, unit)| *unit)?;
        if chosen == self.temperature_unit {
            return None;
        }
        self.temperature_unit = chosen;
        self.dirty = true;
        Some(Action::UpdateTemperatureUnit(chosen))
    }

    fn update(&mut self) {}

    fn on_event(&mut self, event: &PageEvent) -> bool {
        let PageEvent::ConfigChanged(config) = event else {
            return false;
        };
        if self.temperature_unit == config.temperature_unit {
            return false;
        }
        self.temperature_unit = config.temperature_unit;
        self.dirty = true;
        true
    }

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        draw_header(display, &self.look, PAGE_TITLE, true);
        self.look.type_scale.caption.draw(
            display,
            CAPTION,
            self.caption_center(),
            CENTERED,
            LIGHT_GRAY,
        );
        self.draw_control(display);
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
    use crate::ui::core::TouchPoint;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

    fn page(profile: DisplayProfile) -> DisplaySettingsPage {
        DisplaySettingsPage::new(profile, TemperatureUnit::Celsius)
    }

    fn press(point: Point) -> TouchEvent {
        TouchEvent::Press(TouchPoint::new(point.x as u16, point.y as u16))
    }

    #[test]
    fn the_control_fits_inside_the_glass_below_the_header() {
        for profile in PROFILES {
            let page = page(profile);
            let control = page.control_bounds();
            let bottom_right = control.bottom_right().expect("control is not empty");
            assert!(profile.is_visible(control.top_left), "{profile:?}");
            assert!(profile.is_visible(bottom_right), "{profile:?}");
            assert!(control.top_left.y > page.look.content_top());
        }
    }

    #[test]
    fn each_half_is_a_full_touch_target_on_the_reference_panel() {
        let page = page(DisplayProfile::ROUND_466);
        let minimum = page.look.px(TOUCH_TARGET_REF_PX);
        for index in 0..UNITS.len() {
            let segment = page.segment_bounds(index);
            assert!(segment.size.width >= minimum);
            assert!(segment.size.height >= minimum);
        }
    }

    #[test]
    fn choosing_the_other_unit_emits_the_action() {
        for profile in PROFILES {
            let mut page = page(profile);
            let fahrenheit = page.segment_bounds(1).center();
            assert_eq!(
                page.handle_touch(press(fahrenheit)),
                Some(Action::UpdateTemperatureUnit(TemperatureUnit::Fahrenheit))
            );
            assert!(page.is_dirty());
        }
    }

    #[test]
    fn pressing_the_current_choice_does_nothing() {
        let mut page = page(DisplayProfile::ROUND_466);
        page.mark_clean();
        let current = page.segment_bounds(0).center();
        assert_eq!(page.handle_touch(press(current)), None);
        assert!(!page.is_dirty());
    }

    #[test]
    fn header_goes_back() {
        let mut page = page(DisplayProfile::ROUND_466);
        let header = page.look.header_center();
        assert_eq!(page.handle_touch(press(header)), Some(Action::GoBack));
    }
}
