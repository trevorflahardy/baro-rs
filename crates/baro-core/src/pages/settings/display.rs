//! Display settings: home page style and temperature unit.
//!
//! Each setting is a two-way choice, shown as a segmented control: a pill
//! track with the chosen half filled.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::config::{HomePageMode, TemperatureUnit};
use crate::display_profile::DisplayProfile;
use crate::pages::page::Page;
use crate::ui::core::{Action, PageEvent, PageId, TouchEvent};
use crate::ui::gfx::{CENTERED, Canvas, fill_rounded_rect};
use crate::ui::kit::{Look, draw_header};
use crate::ui::styling::{
    COLOR_BACKGROUND, COLOR_EXCELLENT_FOREGROUND, COLOR_FOREGROUND, LIGHT_GRAY,
};

const PAGE_TITLE: &str = "Display";

/// Choices per setting.
const OPTION_COUNT: usize = 2;
const SETTING_COUNT: usize = 2;

/// Centre of the first setting's caption, below the top of the reference
/// panel.
const FIRST_CAPTION_REF_PX: u32 = 134;
/// Distance from a caption's centre to the top of its control.
const CAPTION_TO_CONTROL_REF_PX: u32 = 22;
/// Control height at the reference panel: close to a 9 mm touch target
/// while leaving room for two settings inside the glass.
const CONTROL_HEIGHT_REF_PX: u32 = 96;
/// Distance between the captions of consecutive settings.
const SETTING_PITCH_REF_PX: u32 = 146;
/// Clear space between a control and the edge of the glass.
const CONTROL_SIDE_MARGIN_REF_PX: u32 = 22;
/// Gap between the track and the filled half.
const SEGMENT_INSET_REF_PX: u32 = 6;
const SEGMENT_MIN_INSET_PX: u32 = 2;

/// Text on the filled half: dark on the bright accent.
const COLOR_SELECTED_TEXT: Rgb565 = Rgb565::BLACK;

/// One two-way setting.
struct Setting {
    caption: &'static str,
    options: [&'static str; OPTION_COUNT],
}

const HOME_STYLE: usize = 0;
const TEMPERATURE: usize = 1;

const SETTINGS: [Setting; SETTING_COUNT] = [
    Setting {
        caption: "Home page",
        options: ["Status", "Grid"],
    },
    Setting {
        caption: "Temperature",
        options: ["°C", "°F"],
    },
];

/// Lets the user pick the home page style and the temperature unit.
pub struct DisplaySettingsPage {
    look: Look,
    home_page_mode: HomePageMode,
    temperature_unit: TemperatureUnit,
    dirty: bool,
}

impl DisplaySettingsPage {
    pub fn new(
        profile: DisplayProfile,
        home_page_mode: HomePageMode,
        temperature_unit: TemperatureUnit,
    ) -> Self {
        Self {
            look: Look::new(profile),
            home_page_mode,
            temperature_unit,
            dirty: true,
        }
    }

    /// Index of the option currently chosen for `setting`.
    fn selected(&self, setting: usize) -> usize {
        if setting == TEMPERATURE {
            match self.temperature_unit {
                TemperatureUnit::Celsius => 0,
                TemperatureUnit::Fahrenheit => 1,
            }
        } else {
            match self.home_page_mode {
                HomePageMode::Outdoor => 0,
                HomePageMode::Home => 1,
            }
        }
    }

    /// Store the choice and return the action that applies it.
    fn choose(&mut self, setting: usize, option: usize) -> Action {
        self.dirty = true;
        if setting == HOME_STYLE {
            self.home_page_mode = if option == 0 {
                HomePageMode::Outdoor
            } else {
                HomePageMode::Home
            };
            Action::UpdateHomePageMode(self.home_page_mode)
        } else {
            self.temperature_unit = if option == 0 {
                TemperatureUnit::Celsius
            } else {
                TemperatureUnit::Fahrenheit
            };
            Action::UpdateTemperatureUnit(self.temperature_unit)
        }
    }

    fn caption_center(&self, setting: usize) -> Point {
        let y = self
            .look
            .px(FIRST_CAPTION_REF_PX + setting as u32 * SETTING_PITCH_REF_PX);
        Point::new(self.look.profile.center().x, y as i32)
    }

    /// The track of a setting's control. Every control is as wide as the
    /// narrowest one, so the page reads as one column.
    fn control_bounds(&self, setting: usize) -> Rectangle {
        let height = self.look.px(CONTROL_HEIGHT_REF_PX);
        let margin = self.look.px(CONTROL_SIDE_MARGIN_REF_PX);
        let top_of = |index: usize| {
            self.caption_center(index).y + self.look.px(CAPTION_TO_CONTROL_REF_PX) as i32
        };
        let width = (0..SETTING_COUNT)
            .map(|index| {
                self.look
                    .profile
                    .safe_band(top_of(index), height, margin)
                    .size
                    .width
            })
            .min()
            .unwrap_or(0);
        let left = self.look.profile.center().x - width as i32 / 2;
        Rectangle::new(Point::new(left, top_of(setting)), Size::new(width, height))
    }

    /// Touch and fill area of one half of a control.
    fn segment_bounds(&self, setting: usize, option: usize) -> Rectangle {
        let control = self.control_bounds(setting);
        let width = control.size.width / OPTION_COUNT as u32;
        let left = control.top_left.x + (option as u32 * width) as i32;
        Rectangle::new(
            Point::new(left, control.top_left.y),
            Size::new(width, control.size.height),
        )
    }

    fn draw_setting<D: Canvas>(&self, display: &mut D, index: usize, setting: &Setting) {
        let type_scale = self.look.type_scale;
        type_scale.caption.draw(
            display,
            setting.caption,
            self.caption_center(index),
            CENTERED,
            LIGHT_GRAY,
        );

        let control = self.control_bounds(index);
        fill_rounded_rect(display, control, control.size.height / 2, COLOR_FOREGROUND);

        let inset = self.look.px(SEGMENT_INSET_REF_PX).max(SEGMENT_MIN_INSET_PX);
        let selected = self.selected(index);
        for (option, label) in setting.options.iter().enumerate() {
            let segment = self.segment_bounds(index, option);
            let text_color = if option == selected {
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
            type_scale
                .strong
                .draw(display, label, segment.center(), CENTERED, text_color);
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
        for setting in 0..SETTING_COUNT {
            for option in 0..OPTION_COUNT {
                if !self.segment_bounds(setting, option).contains(point) {
                    continue;
                }
                if option == self.selected(setting) {
                    return None;
                }
                return Some(self.choose(setting, option));
            }
        }
        None
    }

    fn update(&mut self) {}

    fn on_event(&mut self, event: &PageEvent) -> bool {
        let PageEvent::ConfigChanged(config) = event else {
            return false;
        };
        if self.temperature_unit == config.temperature_unit
            && self.home_page_mode == config.home_page_mode
        {
            return false;
        }
        self.temperature_unit = config.temperature_unit;
        self.home_page_mode = config.home_page_mode;
        self.dirty = true;
        true
    }

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        draw_header(display, &self.look, PAGE_TITLE, true);
        for (index, setting) in SETTINGS.iter().enumerate() {
            self.draw_setting(display, index, setting);
        }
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
        DisplaySettingsPage::new(profile, HomePageMode::Outdoor, TemperatureUnit::Celsius)
    }

    fn press(point: Point) -> TouchEvent {
        TouchEvent::Press(TouchPoint {
            x: point.x as u16,
            y: point.y as u16,
        })
    }

    #[test]
    fn controls_fit_inside_the_glass() {
        for profile in PROFILES {
            let page = page(profile);
            for setting in 0..SETTING_COUNT {
                let control = page.control_bounds(setting);
                let bottom_right = control.bottom_right().expect("control is not empty");
                assert!(profile.is_visible(control.top_left), "{profile:?}");
                assert!(profile.is_visible(bottom_right), "{profile:?}");
                assert!(control.top_left.y > page.look.content_top());
            }
            assert!(
                page.control_bounds(0).bottom_right().expect("not empty").y
                    < page.caption_center(1).y
            );
        }
    }

    #[test]
    fn choosing_the_other_option_emits_the_matching_action() {
        for profile in PROFILES {
            let mut page = page(profile);
            let grid = page.segment_bounds(HOME_STYLE, 1).center();
            assert_eq!(
                page.handle_touch(press(grid)),
                Some(Action::UpdateHomePageMode(HomePageMode::Home))
            );
            assert_eq!(page.selected(HOME_STYLE), 1);
            assert!(page.is_dirty());

            let fahrenheit = page.segment_bounds(TEMPERATURE, 1).center();
            assert_eq!(
                page.handle_touch(press(fahrenheit)),
                Some(Action::UpdateTemperatureUnit(TemperatureUnit::Fahrenheit))
            );
        }
    }

    #[test]
    fn pressing_the_current_choice_does_nothing() {
        let mut page = page(DisplayProfile::ROUND_466);
        page.mark_clean();
        let current = page.segment_bounds(TEMPERATURE, 0).center();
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
