//! Settings index: one large button per settings area.
//!
//! The glass has room for two rows of full touch-target height under the
//! header. The first row is one button; the second is split in two, the
//! left part a little wider for the longer label.

use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::display_profile::DisplayProfile;
use crate::pages::page::Page;
use crate::ui::core::{Action, PageEvent, PageId, TouchEvent};
use crate::ui::gfx::{CENTERED, Canvas, LEFT_MIDDLE, fill_rounded_rect};
use crate::ui::kit::{Look, draw_forward_chevron, draw_header};
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND, LIGHT_GRAY, WHITE};

const PAGE_TITLE: &str = "Settings";

/// Row height at the reference panel: a 9 mm touch target.
const ROW_HEIGHT_REF_PX: u32 = 116;
const ROW_GAP_REF_PX: u32 = 12;
/// Clear space between a row and the edge of the glass.
const ROW_SIDE_MARGIN_REF_PX: u32 = 14;
/// Distance from a row's edge to its text and to its chevron.
const ROW_INSET_REF_PX: u32 = 40;
/// Vertical distance between the centres of a row's title and subtitle.
const ROW_LINE_PITCH_REF_PX: u32 = 36;
const CHEVRON_SIZE_REF_PX: u32 = 22;

/// Share of a split row its left button takes.
const LEFT_SHARE_PERCENT: u32 = 56;
const PERCENT: u32 = 100;

/// Rows of buttons under the header.
const ROW_COUNT: usize = 2;

/// Which part of its row a button fills.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Span {
    Full,
    Left,
    Right,
}

struct SettingsCategory {
    label: &'static str,
    /// Second line of a full-width button.
    subtitle: &'static str,
    target: PageId,
    row: usize,
    span: Span,
}

const CATEGORIES: &[SettingsCategory] = &[
    SettingsCategory {
        label: "Display",
        subtitle: "Temperature unit",
        target: PageId::DisplaySettings,
        row: 0,
        span: Span::Full,
    },
    SettingsCategory {
        label: "Diagnostics",
        subtitle: "",
        target: PageId::Diagnostics,
        row: 1,
        span: Span::Left,
    },
    SettingsCategory {
        label: "Pattern",
        subtitle: "",
        target: PageId::TestPattern,
        row: 1,
        span: Span::Right,
    },
];

/// Index of the settings areas.
pub struct SettingsPage {
    look: Look,
    dirty: bool,
}

impl SettingsPage {
    pub fn new(profile: DisplayProfile) -> Self {
        Self {
            look: Look::new(profile),
            dirty: true,
        }
    }

    pub fn init(&mut self) {
        self.dirty = true;
    }

    /// Screen area of row `row`: as wide as the glass allows at its height.
    /// Every row is as wide as the narrowest one, so the list reads as one
    /// column.
    fn row_bounds(&self, row: usize) -> Rectangle {
        let height = self.look.px(ROW_HEIGHT_REF_PX);
        let pitch = height + self.look.px(ROW_GAP_REF_PX);
        let margin = self.look.px(ROW_SIDE_MARGIN_REF_PX);
        let top_of = |row: usize| self.look.content_top() + (row as u32 * pitch) as i32;
        let width = (0..ROW_COUNT)
            .map(|row| {
                self.look
                    .profile
                    .safe_band(top_of(row), height, margin)
                    .size
                    .width
            })
            .min()
            .unwrap_or(0);
        let left = self.look.profile.center().x - width as i32 / 2;
        Rectangle::new(Point::new(left, top_of(row)), Size::new(width, height))
    }

    /// Screen area of a category's button.
    fn button_bounds(&self, category: &SettingsCategory) -> Rectangle {
        let row = self.row_bounds(category.row);
        let shared = row.size.width.saturating_sub(self.look.px(ROW_GAP_REF_PX));
        let left_width = shared * LEFT_SHARE_PERCENT / PERCENT;
        let right_width = shared - left_width;
        match category.span {
            Span::Full => row,
            Span::Left => Rectangle::new(row.top_left, Size::new(left_width, row.size.height)),
            Span::Right => {
                let left = row.top_left.x + (row.size.width - right_width) as i32;
                Rectangle::new(
                    Point::new(left, row.top_left.y),
                    Size::new(right_width, row.size.height),
                )
            }
        }
    }

    fn draw_button<D: Canvas>(&self, display: &mut D, category: &SettingsCategory) {
        let bounds = self.button_bounds(category);
        fill_rounded_rect(display, bounds, bounds.size.height / 2, COLOR_FOREGROUND);
        if category.span != Span::Full {
            let font = self.look.type_scale.body;
            font.draw(display, category.label, bounds.center(), CENTERED, WHITE);
            return;
        }

        let inset = self.look.px(ROW_INSET_REF_PX) as i32;
        let half_pitch = self.look.px(ROW_LINE_PITCH_REF_PX) as i32 / 2;
        let center = bounds.center();
        let text_x = bounds.top_left.x + inset;
        let type_scale = self.look.type_scale;
        type_scale.body.draw(
            display,
            category.label,
            Point::new(text_x, center.y - half_pitch),
            LEFT_MIDDLE,
            WHITE,
        );
        type_scale.caption.draw(
            display,
            category.subtitle,
            Point::new(text_x, center.y + half_pitch),
            LEFT_MIDDLE,
            LIGHT_GRAY,
        );

        let chevron_x = bounds.top_left.x + bounds.size.width as i32 - inset;
        draw_forward_chevron(
            display,
            &self.look,
            Point::new(chevron_x, center.y),
            self.look.px(CHEVRON_SIZE_REF_PX),
            LIGHT_GRAY,
        );
    }
}

impl Page for SettingsPage {
    fn id(&self) -> PageId {
        PageId::Settings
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
        CATEGORIES
            .iter()
            .find(|category| self.button_bounds(category).contains(point))
            .map(|category| Action::NavigateToPage(category.target))
    }

    fn update(&mut self) {}

    fn on_event(&mut self, _event: &PageEvent) -> bool {
        false
    }

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        draw_header(display, &self.look, PAGE_TITLE, true);
        for category in CATEGORIES {
            self.draw_button(display, category);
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

    fn press(point: Point) -> TouchEvent {
        TouchEvent::Press(TouchPoint {
            x: point.x as u16,
            y: point.y as u16,
        })
    }

    #[test]
    fn rows_fit_inside_the_glass_without_overlapping() {
        for profile in PROFILES {
            let page = SettingsPage::new(profile);
            let mut previous_bottom = page.look.content_top();
            for index in 0..ROW_COUNT {
                let row = page.row_bounds(index);
                let bottom_right = row.bottom_right().expect("row is not empty");
                assert!(row.top_left.y >= previous_bottom);
                assert!(profile.is_visible(row.top_left), "{profile:?} row {index}");
                assert!(profile.is_visible(bottom_right), "{profile:?} row {index}");
                previous_bottom = bottom_right.y + 1;
            }
        }
    }

    #[test]
    fn buttons_stay_inside_their_row_and_apart() {
        for profile in PROFILES {
            let page = SettingsPage::new(profile);
            for (index, category) in CATEGORIES.iter().enumerate() {
                assert!(category.row < ROW_COUNT);
                let button = page.button_bounds(category);
                let row = page.row_bounds(category.row);
                assert_eq!(button.intersection(&row), button, "{profile:?}");
                for other in &CATEGORIES[index + 1..] {
                    let overlap = button.intersection(&page.button_bounds(other));
                    assert!(overlap.is_zero_sized(), "{profile:?}");
                }
            }
        }
    }

    #[test]
    fn button_labels_fit_their_buttons() {
        for profile in PROFILES {
            let page = SettingsPage::new(profile);
            let font = page.look.type_scale.body;
            for category in CATEGORIES {
                let button = page.button_bounds(category);
                // A pill's ends are rounded: at the top and bottom of a line
                // of text they have already cut into its width.
                let radius = i64::from(button.size.height / 2);
                let half_line = i64::from(font.line_height() / 2);
                let end_inset = radius - (radius * radius - half_line * half_line).isqrt();
                let room = i64::from(button.size.width) - 2 * end_inset;
                assert!(
                    i64::from(font.text_width(category.label)) < room,
                    "{profile:?} {}",
                    category.label
                );
            }
        }
    }

    #[test]
    fn buttons_are_a_full_touch_target_on_the_amoled() {
        let page = SettingsPage::new(DisplayProfile::ROUND_466);
        for category in CATEGORIES {
            let button = page.button_bounds(category);
            assert!(button.size.height >= ROW_HEIGHT_REF_PX);
            assert!(button.size.width >= ROW_HEIGHT_REF_PX);
        }
    }

    #[test]
    fn pressing_a_row_opens_its_page() {
        for profile in PROFILES {
            let mut page = SettingsPage::new(profile);
            for category in CATEGORIES {
                let center = page.button_bounds(category).center();
                assert_eq!(
                    page.handle_touch(press(center)),
                    Some(Action::NavigateToPage(category.target))
                );
            }
        }
    }

    #[test]
    fn pressing_the_header_goes_back() {
        let mut page = SettingsPage::new(DisplayProfile::ROUND_466);
        let header = page.look.header_center();
        assert_eq!(page.handle_touch(press(header)), Some(Action::GoBack));
    }
}
