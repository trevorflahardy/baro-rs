//! Display settings: the temperature unit and the panel brightness.
//!
//! Two rows, each a caption over a pill track with two halves to touch. The
//! unit is a segmented control with the chosen half filled. Brightness is a
//! stepper: the left half dims, the right half brightens, and pips between
//! them show the level. A row of one target per level would not fit: the
//! reference panel is four touch targets wide at its widest.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::config::{BrightnessLevel, TemperatureUnit};
use crate::display_profile::DisplayProfile;
use crate::pages::page::Page;
use crate::ui::core::{Action, PageEvent, PageId, TouchEvent};
use crate::ui::gfx::{CENTERED, Canvas, fill_rounded_rect, stroke_line};
use crate::ui::kit::{Look, TOUCH_TARGET_REF_PX, draw_header};
use crate::ui::styling::{
    COLOR_BACKGROUND, COLOR_EXCELLENT_FOREGROUND, COLOR_FOREGROUND, DARK_GRAY, LIGHT_GRAY, WHITE,
};

const PAGE_TITLE: &str = "Display";

/// The choices, in the order they are drawn.
const UNITS: [TemperatureUnit; 2] = [TemperatureUnit::Celsius, TemperatureUnit::Fahrenheit];

/// Halves of a control: each is one touch target.
const HALF_COUNT: usize = 2;
const DIMMER_HALF: usize = 0;
const BRIGHTER_HALF: usize = 1;

/// Centre of the first caption, below the top of the reference panel.
const FIRST_CAPTION_REF_PX: u32 = 138;
/// Distance from one row's caption to the next row's.
const ROW_PITCH_REF_PX: u32 = 132;
/// Distance from a caption's centre to the top of its control.
const CAPTION_TO_CONTROL_REF_PX: u32 = 18;
/// Height of the track. The touch target of each half is taller: it reaches
/// up over the caption.
const CONTROL_HEIGHT_REF_PX: u32 = 92;
/// Clear space between a control and the edge of the glass.
const CONTROL_SIDE_MARGIN_REF_PX: u32 = 26;
/// Gap between the track and the filled half.
const SEGMENT_INSET_REF_PX: u32 = 7;
const SEGMENT_MIN_INSET_PX: u32 = 2;

/// Centre of the minus and plus signs, in from their end of the track.
const STEP_SIGN_CENTER_REF_PX: u32 = 56;
/// Half the length of a stroke of the minus and plus signs.
const STEP_SIGN_ARM_REF_PX: u32 = 13;
const STEP_SIGN_MIN_ARM_PX: u32 = 4;

/// One pip per brightness level.
const PIP_WIDTH_REF_PX: u32 = 14;
const PIP_HEIGHT_REF_PX: u32 = 36;
const PIP_GAP_REF_PX: u32 = 10;
const PIP_MIN_WIDTH_PX: u32 = 3;
const PIP_MIN_GAP_PX: u32 = 2;

/// Text on the filled half: dark on the bright accent.
const COLOR_SELECTED_TEXT: Rgb565 = Rgb565::BLACK;
/// A pip above the chosen level, and a sign that can step no further.
const COLOR_INACTIVE: Rgb565 = DARK_GRAY;

/// The settings on this page, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Temperature,
    Brightness,
}

impl Row {
    const ALL: [Self; 2] = [Self::Temperature, Self::Brightness];

    const fn caption(self) -> &'static str {
        match self {
            Self::Temperature => "Temperature",
            Self::Brightness => "Brightness",
        }
    }

    const fn index(self) -> u32 {
        self as u32
    }
}

/// Lets the user pick the temperature unit and the panel brightness.
pub struct DisplaySettingsPage {
    look: Look,
    temperature_unit: TemperatureUnit,
    brightness: BrightnessLevel,
    dirty: bool,
}

impl DisplaySettingsPage {
    pub fn new(
        profile: DisplayProfile,
        temperature_unit: TemperatureUnit,
        brightness: BrightnessLevel,
    ) -> Self {
        Self {
            look: Look::new(profile),
            temperature_unit,
            brightness,
            dirty: true,
        }
    }

    fn caption_center(&self, row: Row) -> Point {
        let below_top = FIRST_CAPTION_REF_PX + row.index() * ROW_PITCH_REF_PX;
        Point::new(self.look.profile.center().x, self.look.px(below_top) as i32)
    }

    /// The track of a row's control: as wide as the glass allows at its
    /// height.
    fn control_bounds(&self, row: Row) -> Rectangle {
        let top = self.caption_center(row).y + self.look.px(CAPTION_TO_CONTROL_REF_PX) as i32;
        self.look.profile.safe_band(
            top,
            self.look.px(CONTROL_HEIGHT_REF_PX),
            self.look.px(CONTROL_SIDE_MARGIN_REF_PX),
        )
    }

    /// One half of a row's track.
    fn half_bounds(&self, row: Row, half: usize) -> Rectangle {
        let control = self.control_bounds(row);
        let width = control.size.width / HALF_COUNT as u32;
        let left = control.top_left.x + (half as u32 * width) as i32;
        Rectangle::new(
            Point::new(left, control.top_left.y),
            Size::new(width, control.size.height),
        )
    }

    /// Where a touch counts for one half of a row: the half of the track,
    /// reaching up over the caption to the height of a touch target.
    fn touch_bounds(&self, row: Row, half: usize) -> Rectangle {
        let drawn = self.half_bounds(row, half);
        let height = self.look.px(TOUCH_TARGET_REF_PX).max(drawn.size.height);
        let raised_by = (height - drawn.size.height) as i32;
        Rectangle::new(
            drawn.top_left - Point::new(0, raised_by),
            Size::new(drawn.size.width, height),
        )
    }

    /// The row and half under `point`, if any.
    fn target_at(&self, point: Point) -> Option<(Row, usize)> {
        Row::ALL.into_iter().find_map(|row| {
            (0..HALF_COUNT)
                .find(|half| self.touch_bounds(row, *half).contains(point))
                .map(|half| (row, half))
        })
    }

    fn choose_unit(&mut self, half: usize) -> Option<Action> {
        let chosen = *UNITS.get(half)?;
        if chosen == self.temperature_unit {
            return None;
        }
        self.temperature_unit = chosen;
        self.dirty = true;
        Some(Action::UpdateTemperatureUnit(chosen))
    }

    /// The level one step from the current one in the direction of `half`,
    /// or `None` at the end of the range.
    fn stepped(&self, half: usize) -> Option<BrightnessLevel> {
        match half {
            DIMMER_HALF => self.brightness.dimmer(),
            BRIGHTER_HALF => self.brightness.brighter(),
            _ => None,
        }
    }

    fn step_brightness(&mut self, half: usize) -> Option<Action> {
        let chosen = self.stepped(half)?;
        self.brightness = chosen;
        self.dirty = true;
        Some(Action::UpdateBrightness(chosen))
    }

    fn draw_track<D: Canvas>(&self, display: &mut D, row: Row) {
        let control = self.control_bounds(row);
        fill_rounded_rect(display, control, control.size.height / 2, COLOR_FOREGROUND);
    }

    fn draw_unit_control<D: Canvas>(&self, display: &mut D) {
        self.draw_track(display, Row::Temperature);

        let inset = self.look.px(SEGMENT_INSET_REF_PX).max(SEGMENT_MIN_INSET_PX);
        for (index, unit) in UNITS.iter().enumerate() {
            let segment = self.half_bounds(Row::Temperature, index);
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

    fn draw_brightness_control<D: Canvas>(&self, display: &mut D) {
        self.draw_track(display, Row::Brightness);
        self.draw_step_sign(display, DIMMER_HALF);
        self.draw_step_sign(display, BRIGHTER_HALF);
        self.draw_pips(display);
    }

    /// Centre of the minus (`DIMMER_HALF`) or plus (`BRIGHTER_HALF`) sign.
    fn step_sign_center(&self, half: usize) -> Point {
        let control = self.control_bounds(Row::Brightness);
        let from_end = self.look.px(STEP_SIGN_CENTER_REF_PX) as i32;
        let x = if half == DIMMER_HALF {
            control.top_left.x + from_end
        } else {
            control.top_left.x + control.size.width as i32 - from_end
        };
        Point::new(x, control.center().y)
    }

    /// A minus or plus sign, dimmed when the level cannot go further that
    /// way.
    fn draw_step_sign<D: Canvas>(&self, display: &mut D, half: usize) {
        let color = if self.stepped(half).is_some() {
            WHITE
        } else {
            COLOR_INACTIVE
        };
        let center = self.step_sign_center(half);
        let arm = self.look.px(STEP_SIGN_ARM_REF_PX).max(STEP_SIGN_MIN_ARM_PX) as i32;
        let stroke = self.look.icon_stroke();
        stroke_line(
            display,
            center - Point::new(arm, 0),
            center + Point::new(arm, 0),
            stroke,
            color,
        );
        if half == BRIGHTER_HALF {
            stroke_line(
                display,
                center - Point::new(0, arm),
                center + Point::new(0, arm),
                stroke,
                color,
            );
        }
    }

    /// The pip of the level at `index`, centred as a group in the track.
    fn pip_bounds(&self, index: usize) -> Rectangle {
        let control = self.control_bounds(Row::Brightness);
        let width = self.look.px(PIP_WIDTH_REF_PX).max(PIP_MIN_WIDTH_PX);
        let gap = self.look.px(PIP_GAP_REF_PX).max(PIP_MIN_GAP_PX);
        let height = self.look.px(PIP_HEIGHT_REF_PX);
        let count = BrightnessLevel::ALL.len() as u32;
        let group_width = count * width + (count - 1) * gap;
        let center = control.center();
        let left = center.x - (group_width / 2) as i32 + (index as u32 * (width + gap)) as i32;
        Rectangle::new(
            Point::new(left, center.y - (height / 2) as i32),
            Size::new(width, height),
        )
    }

    /// One pip per level, lit up to the chosen one.
    fn draw_pips<D: Canvas>(&self, display: &mut D) {
        for level in BrightnessLevel::ALL {
            let pip = self.pip_bounds(level.index());
            let color = if level <= self.brightness {
                COLOR_EXCELLENT_FOREGROUND
            } else {
                COLOR_INACTIVE
            };
            fill_rounded_rect(display, pip, pip.size.width / 2, color);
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
        match self.target_at(point)? {
            (Row::Temperature, half) => self.choose_unit(half),
            (Row::Brightness, half) => self.step_brightness(half),
        }
    }

    fn update(&mut self) {}

    fn on_event(&mut self, event: &PageEvent) -> bool {
        let PageEvent::ConfigChanged(config) = event else {
            return false;
        };
        if self.temperature_unit == config.temperature_unit && self.brightness == config.brightness
        {
            return false;
        }
        self.temperature_unit = config.temperature_unit;
        self.brightness = config.brightness;
        self.dirty = true;
        true
    }

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        draw_header(display, &self.look, PAGE_TITLE, true);
        for row in Row::ALL {
            self.look.type_scale.caption.draw(
                display,
                row.caption(),
                self.caption_center(row),
                CENTERED,
                LIGHT_GRAY,
            );
        }
        self.draw_unit_control(display);
        self.draw_brightness_control(display);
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
    use crate::config::DeviceConfig;
    use crate::ui::core::TouchPoint;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

    fn page_at(profile: DisplayProfile, brightness: BrightnessLevel) -> DisplaySettingsPage {
        DisplaySettingsPage::new(profile, TemperatureUnit::Celsius, brightness)
    }

    fn page(profile: DisplayProfile) -> DisplaySettingsPage {
        page_at(profile, BrightnessLevel::Medium)
    }

    fn press(point: Point) -> TouchEvent {
        TouchEvent::Press(TouchPoint::new(point.x as u16, point.y as u16))
    }

    fn bottom_right(rectangle: Rectangle) -> Point {
        rectangle.bottom_right().expect("rectangle is not empty")
    }

    #[test]
    fn the_controls_fit_inside_the_glass_below_the_header() {
        for profile in PROFILES {
            let page = page(profile);
            for row in Row::ALL {
                let control = page.control_bounds(row);
                assert!(profile.is_visible(control.top_left), "{profile:?}");
                assert!(profile.is_visible(bottom_right(control)), "{profile:?}");
                assert!(control.top_left.y > page.look.content_top());
            }
        }
    }

    #[test]
    fn brightness_sits_under_the_temperature_unit() {
        for profile in PROFILES {
            let page = page(profile);
            let unit_bottom = bottom_right(page.control_bounds(Row::Temperature)).y;
            let caption = page.caption_center(Row::Brightness).y;
            let cap_height = page.look.type_scale.caption.cap_height_px;
            assert!(caption - cap_height / 2 > unit_bottom, "{profile:?}");
            assert!(page.control_bounds(Row::Brightness).top_left.y > caption);
        }
    }

    #[test]
    fn every_half_is_a_full_touch_target() {
        for profile in PROFILES {
            let page = page(profile);
            let minimum = page.look.px(TOUCH_TARGET_REF_PX);
            for row in Row::ALL {
                for half in 0..HALF_COUNT {
                    let target = page.touch_bounds(row, half);
                    assert!(target.size.width >= minimum, "{profile:?} {row:?}");
                    assert!(target.size.height >= minimum, "{profile:?} {row:?}");
                }
            }
        }
    }

    #[test]
    fn touch_targets_keep_clear_of_the_header_and_of_each_other() {
        for profile in PROFILES {
            let page = page(profile);
            let targets: [Rectangle; 4] = [
                page.touch_bounds(Row::Temperature, 0),
                page.touch_bounds(Row::Temperature, 1),
                page.touch_bounds(Row::Brightness, 0),
                page.touch_bounds(Row::Brightness, 1),
            ];
            for (index, target) in targets.iter().enumerate() {
                assert!(target.top_left.y >= page.look.content_top(), "{profile:?}");
                for other in &targets[index + 1..] {
                    assert!(target.intersection(other).is_zero_sized(), "{profile:?}");
                }
            }
        }
    }

    #[test]
    fn the_pips_and_signs_fit_in_the_track_without_touching() {
        for profile in PROFILES {
            let page = page(profile);
            let control = page.control_bounds(Row::Brightness);
            let arm = page.look.px(STEP_SIGN_ARM_REF_PX).max(STEP_SIGN_MIN_ARM_PX) as i32;
            let first = page.pip_bounds(0);
            let last = page.pip_bounds(BrightnessLevel::ALL.len() - 1);
            assert!(control.contains(first.top_left), "{profile:?}");
            assert!(control.contains(bottom_right(last)), "{profile:?}");
            assert!(page.step_sign_center(DIMMER_HALF).x + arm < first.top_left.x);
            assert!(page.step_sign_center(BRIGHTER_HALF).x - arm > bottom_right(last).x);
            assert!(page.step_sign_center(DIMMER_HALF).x - arm > control.top_left.x);
            for index in 1..BrightnessLevel::ALL.len() {
                let previous = bottom_right(page.pip_bounds(index - 1));
                assert!(page.pip_bounds(index).top_left.x > previous.x + 1);
            }
        }
    }

    #[test]
    fn choosing_the_other_unit_emits_the_action() {
        for profile in PROFILES {
            let mut page = page(profile);
            let fahrenheit = page.half_bounds(Row::Temperature, 1).center();
            assert_eq!(
                page.handle_touch(press(fahrenheit)),
                Some(Action::UpdateTemperatureUnit(TemperatureUnit::Fahrenheit))
            );
            assert!(page.is_dirty());
        }
    }

    #[test]
    fn pressing_the_current_unit_does_nothing() {
        let mut page = page(DisplayProfile::ROUND_466);
        page.mark_clean();
        let current = page.half_bounds(Row::Temperature, 0).center();
        assert_eq!(page.handle_touch(press(current)), None);
        assert!(!page.is_dirty());
    }

    #[test]
    fn the_plus_half_steps_one_level_brighter() {
        for profile in PROFILES {
            let mut page = page(profile);
            page.mark_clean();
            let plus = page.step_sign_center(BRIGHTER_HALF);
            assert_eq!(
                page.handle_touch(press(plus)),
                Some(Action::UpdateBrightness(BrightnessLevel::High)),
                "{profile:?}"
            );
            assert_eq!(page.brightness, BrightnessLevel::High);
            assert!(page.is_dirty());
        }
    }

    #[test]
    fn the_minus_half_steps_one_level_dimmer() {
        for profile in PROFILES {
            let mut page = page(profile);
            let minus = page.step_sign_center(DIMMER_HALF);
            assert_eq!(
                page.handle_touch(press(minus)),
                Some(Action::UpdateBrightness(BrightnessLevel::Low)),
                "{profile:?}"
            );
        }
    }

    #[test]
    fn every_level_can_be_reached_from_either_end() {
        let mut page = page_at(DisplayProfile::ROUND_466, BrightnessLevel::Lowest);
        let plus = page.step_sign_center(BRIGHTER_HALF);
        let minus = page.step_sign_center(DIMMER_HALF);
        for level in &BrightnessLevel::ALL[1..] {
            assert_eq!(
                page.handle_touch(press(plus)),
                Some(Action::UpdateBrightness(*level))
            );
        }
        for level in BrightnessLevel::ALL[..BrightnessLevel::ALL.len() - 1]
            .iter()
            .rev()
        {
            assert_eq!(
                page.handle_touch(press(minus)),
                Some(Action::UpdateBrightness(*level))
            );
        }
    }

    #[test]
    fn stepping_past_either_end_does_nothing() {
        let mut brightest = page_at(DisplayProfile::ROUND_466, BrightnessLevel::Full);
        brightest.mark_clean();
        let plus = brightest.step_sign_center(BRIGHTER_HALF);
        assert_eq!(brightest.handle_touch(press(plus)), None);
        assert!(!brightest.is_dirty());

        let mut dimmest = page_at(DisplayProfile::ROUND_466, BrightnessLevel::Lowest);
        dimmest.mark_clean();
        let minus = dimmest.step_sign_center(DIMMER_HALF);
        assert_eq!(dimmest.handle_touch(press(minus)), None);
        assert!(!dimmest.is_dirty());
    }

    #[test]
    fn a_press_on_the_caption_above_a_half_counts_for_that_half() {
        let mut page = page(DisplayProfile::ROUND_466);
        let target = page.touch_bounds(Row::Brightness, BRIGHTER_HALF);
        let top = Point::new(target.center().x, target.top_left.y);
        assert_eq!(
            page.handle_touch(press(top)),
            Some(Action::UpdateBrightness(BrightnessLevel::High))
        );
    }

    #[test]
    fn a_changed_configuration_is_shown() {
        let mut page = page(DisplayProfile::ROUND_466);
        page.mark_clean();
        let same = DeviceConfig::new(TemperatureUnit::Celsius, BrightnessLevel::Medium);
        assert!(!page.on_event(&PageEvent::ConfigChanged(same)));
        assert!(!page.is_dirty());

        let dimmed = DeviceConfig::new(TemperatureUnit::Celsius, BrightnessLevel::Lowest);
        assert!(page.on_event(&PageEvent::ConfigChanged(dimmed)));
        assert_eq!(page.brightness, BrightnessLevel::Lowest);
        assert!(page.is_dirty());
    }

    #[test]
    fn header_goes_back() {
        let mut page = page(DisplayProfile::ROUND_466);
        let header = page.look.header_center();
        assert_eq!(page.handle_touch(press(header)), Some(Action::GoBack));
    }
}
