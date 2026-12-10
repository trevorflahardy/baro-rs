//! A vertical list of equal rows that scrolls by touch.
//!
//! The list owns the geometry and the gesture, not what a row shows: a page
//! asks it where each row is and what a touch meant, and draws its rows
//! itself (usually with [`draw_row`]).
//!
//! A press changes nothing on screen. Dragging further than the slop
//! scrolls; lifting the finger without having scrolled selects the row the
//! press landed on. Both matter to the display manager, which drops the rest
//! of a touch whose press already redrew the page.
//!
//! On a round panel a row is as wide as the glass allows where it is on
//! screen at that moment, so rows narrow towards the top and bottom of the
//! viewport as they scroll past.

use core::ops::Range;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::display_profile::DisplayProfile;
use crate::ui::core::TouchEvent;
use crate::ui::gfx::{Arc, Canvas, Font, LEFT_MIDDLE, fill_rounded_rect, stroke_arc};
use crate::ui::kit::{Look, draw_forward_chevron};
use crate::ui::styling::{COLOR_STROKE, LIGHT_GRAY, WHITE};

/// Height of a row at the reference panel: a full touch target.
pub const ROW_HEIGHT_REF_PX: u32 = crate::ui::kit::TOUCH_TARGET_REF_PX;
/// Space between rows.
pub const ROW_GAP_REF_PX: u32 = 10;
/// How far a finger may move before a touch is a scroll and not a tap.
pub const TAP_SLOP_REF_PX: u32 = 24;
/// Clear space between a row and the edge of the glass.
pub const ROW_SIDE_MARGIN_REF_PX: u32 = 14;
/// Space left under the viewport at the bottom of a round panel, where the
/// glass is too narrow for a row.
const ROUND_BOTTOM_MARGIN_REF_PX: u32 = 60;

/// Distance from a row's edge to its text and to its trailing mark.
const ROW_INSET_REF_PX: u32 = 34;
/// Vertical distance between the centres of a row's title and subtitle.
const ROW_LINE_PITCH_REF_PX: u32 = 36;
const CHEVRON_SIZE_REF_PX: u32 = 22;
/// Written after text cut short to fit its row.
pub const ELLIPSIS: &str = "...";

/// The scroll indicator: a short arc along the right of a round panel, or a
/// bar along the right edge of a rectangular one.
const INDICATOR_THICKNESS_REF_PX: u32 = 6;
const INDICATOR_MIN_THICKNESS_PX: u32 = 2;
const INDICATOR_EDGE_GAP_REF_PX: u32 = 4;
/// The arc the indicator's track covers, centred on 3 o'clock.
const INDICATOR_TRACK_DECIDEGREES: i32 = 600;
const INDICATOR_TRACK_START_DECIDEGREES: i32 = -INDICATOR_TRACK_DECIDEGREES / 2;
/// Shortest the thumb gets, as a share of the track, in per mille.
const INDICATOR_MIN_THUMB_PER_MILLE: u32 = 150;
const PER_MILLE: u32 = 1000;

/// What a touch meant to the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListGesture {
    /// Nothing the page needs to act on.
    None,
    /// The list moved; it must be drawn again.
    Scrolled,
    /// This row was tapped.
    Tapped(usize),
}

/// A touch that began inside the viewport.
#[derive(Debug, Clone, Copy)]
struct ListTouch {
    start_y: i32,
    start_offset_px: u32,
    pressed_row: Option<usize>,
    scrolling: bool,
}

/// Geometry and gesture of a scrolling list of equal rows.
#[derive(Debug, Clone)]
pub struct ScrollList {
    viewport: Rectangle,
    row_height_px: u32,
    row_gap_px: u32,
    slop_px: u32,
    row_count: usize,
    offset_px: u32,
    touch: Option<ListTouch>,
}

impl ScrollList {
    /// A list of `row_count` rows shown in `viewport`.
    pub fn new(
        viewport: Rectangle,
        row_height_px: u32,
        row_gap_px: u32,
        slop_px: u32,
        row_count: usize,
    ) -> Self {
        Self {
            viewport,
            row_height_px: row_height_px.max(1),
            row_gap_px,
            slop_px,
            row_count,
            offset_px: 0,
            touch: None,
        }
    }

    /// The usual list for a page with a header: from under the header to the
    /// bottom of the glass, with rows of a full touch target.
    pub fn below_header(look: &Look, row_count: usize) -> Self {
        Self::new(
            Self::viewport_below_header(look),
            look.px(ROW_HEIGHT_REF_PX),
            look.px(ROW_GAP_REF_PX),
            look.px(TAP_SLOP_REF_PX),
            row_count,
        )
    }

    /// From the bottom of the header to the bottom of the glass, less a
    /// margin on a round panel where the glass is too narrow for a row.
    pub fn viewport_below_header(look: &Look) -> Rectangle {
        let top = look.content_top();
        let profile = look.profile;
        let bottom_margin = if profile.is_round() {
            look.px(ROUND_BOTTOM_MARGIN_REF_PX) as i32
        } else {
            0
        };
        let bottom = profile.height_px() as i32 - bottom_margin;
        Rectangle::new(
            Point::new(0, top),
            Size::new(u32::from(profile.width_px()), (bottom - top).max(0) as u32),
        )
    }

    pub fn viewport(&self) -> Rectangle {
        self.viewport
    }

    pub fn row_count(&self) -> usize {
        self.row_count
    }

    /// Change the number of rows, keeping the offset inside the new range.
    pub fn set_row_count(&mut self, row_count: usize) {
        self.row_count = row_count;
        self.offset_px = self.offset_px.min(self.max_offset_px());
    }

    /// Distance from the top of one row to the top of the next.
    pub fn pitch_px(&self) -> u32 {
        self.row_height_px + self.row_gap_px
    }

    pub fn row_height_px(&self) -> u32 {
        self.row_height_px
    }

    /// Height of every row with the gaps between them.
    pub fn content_height_px(&self) -> u32 {
        let rows = u32::try_from(self.row_count).unwrap_or(u32::MAX);
        rows.saturating_mul(self.pitch_px())
            .saturating_sub(self.row_gap_px)
    }

    /// Furthest the list scrolls: none when every row fits.
    pub fn max_offset_px(&self) -> u32 {
        self.content_height_px()
            .saturating_sub(self.viewport.size.height)
    }

    /// How far the list is scrolled from its top.
    pub fn offset_px(&self) -> u32 {
        self.offset_px
    }

    pub fn is_scrollable(&self) -> bool {
        self.max_offset_px() > 0
    }

    /// Scroll to `offset_px`, kept inside the list. Returns whether the
    /// list moved.
    pub fn scroll_to(&mut self, offset_px: i64) -> bool {
        let max = i64::from(self.max_offset_px());
        let clamped = offset_px.clamp(0, max) as u32;
        let moved = clamped != self.offset_px;
        self.offset_px = clamped;
        moved
    }

    /// Screen row of the top of row `index`.
    pub fn row_top(&self, index: usize) -> i32 {
        let index = i64::try_from(index).unwrap_or(i64::MAX);
        let top = i64::from(self.viewport.top_left.y) + index * i64::from(self.pitch_px())
            - i64::from(self.offset_px);
        top.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }

    /// Rows at least partly inside the viewport.
    pub fn visible_rows(&self) -> Range<usize> {
        let pitch = self.pitch_px() as usize;
        let first = self.offset_px as usize / pitch;
        let shown_to = self.offset_px as usize + self.viewport.size.height as usize;
        let last = shown_to.div_ceil(pitch);
        first.min(self.row_count)..last.min(self.row_count)
    }

    /// The row under screen row `y`, if `y` is inside the viewport and on a
    /// row rather than in a gap.
    pub fn row_at(&self, y: i32) -> Option<usize> {
        let viewport_top = self.viewport.top_left.y;
        let inside = y >= viewport_top && y < viewport_top + self.viewport.size.height as i32;
        if !inside {
            return None;
        }
        let from_top = (y - viewport_top) as u32 + self.offset_px;
        let index = (from_top / self.pitch_px()) as usize;
        let on_row = from_top % self.pitch_px() < self.row_height_px;
        (on_row && index < self.row_count).then_some(index)
    }

    /// Follow a touch. The page passes every touch event; one that starts
    /// outside the viewport is left to the page.
    pub fn handle_touch(&mut self, event: TouchEvent) -> ListGesture {
        match event {
            TouchEvent::Press(point) => {
                let point = point.to_point();
                self.touch = self.viewport.contains(point).then_some(ListTouch {
                    start_y: point.y,
                    start_offset_px: self.offset_px,
                    pressed_row: self.row_at(point.y),
                    scrolling: false,
                });
                ListGesture::None
            }
            TouchEvent::Drag(point) => self.follow_drag(point.to_point().y),
            TouchEvent::Release(point) => self.finish_touch(point.to_point().y),
        }
    }

    fn follow_drag(&mut self, y: i32) -> ListGesture {
        let Some(touch) = self.touch.as_mut() else {
            return ListGesture::None;
        };
        let moved_px = touch.start_y - y;
        if !touch.scrolling && moved_px.unsigned_abs() > self.slop_px {
            touch.scrolling = true;
        }
        if !touch.scrolling {
            return ListGesture::None;
        }
        let target = i64::from(touch.start_offset_px) + i64::from(moved_px);
        if self.scroll_to(target) {
            ListGesture::Scrolled
        } else {
            ListGesture::None
        }
    }

    fn finish_touch(&mut self, y: i32) -> ListGesture {
        // A drag the display manager dropped still counts: the release says
        // where the finger ended up.
        let scrolled = self.follow_drag(y);
        let Some(touch) = self.touch.take() else {
            return ListGesture::None;
        };
        if touch.scrolling {
            return scrolled;
        }
        match touch.pressed_row {
            Some(row) if self.row_at(y) == Some(row) => ListGesture::Tapped(row),
            _ => ListGesture::None,
        }
    }

    /// Where row `index` is drawn: as wide as the glass allows over the part
    /// of it inside the viewport, less `margin_px` on each side.
    pub fn row_bounds(&self, index: usize, profile: &DisplayProfile, margin_px: u32) -> Rectangle {
        let top = self.row_top(index);
        let viewport_top = self.viewport.top_left.y;
        let viewport_bottom = viewport_top + self.viewport.size.height as i32;
        let shown_top = top.max(viewport_top);
        let shown_bottom = (top + self.row_height_px as i32).min(viewport_bottom);
        let shown_height = (shown_bottom - shown_top).max(1) as u32;
        let band = profile.safe_band(shown_top, shown_height, margin_px);
        Rectangle::new(
            Point::new(band.top_left.x, top),
            Size::new(band.size.width, self.row_height_px),
        )
    }
}

/// What a row says.
#[derive(Debug, Clone, Copy)]
pub struct RowText<'a> {
    pub title: &'a str,
    /// A second, quieter line, or none.
    pub subtitle: Option<&'a str>,
    pub title_color: Rgb565,
    pub subtitle_color: Rgb565,
}

impl<'a> RowText<'a> {
    /// A white title over an optional grey subtitle.
    pub const fn new(title: &'a str, subtitle: Option<&'a str>) -> Self {
        Self {
            title,
            subtitle,
            title_color: WHITE,
            subtitle_color: LIGHT_GRAY,
        }
    }
}

/// What sits at the right end of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trailing {
    Nothing,
    /// The row opens a page.
    Chevron,
    /// Room kept for a mark the page draws itself.
    Reserved {
        width_px: u32,
    },
}

/// Distance from a row's edge to its text and trailing mark.
pub fn row_inset_px(look: &Look) -> u32 {
    look.px(ROW_INSET_REF_PX)
}

/// Draw a row: a pill filled with `fill`, its text and its trailing mark.
pub fn draw_row<C: Canvas>(
    canvas: &mut C,
    look: &Look,
    bounds: Rectangle,
    fill: Rgb565,
    text: &RowText<'_>,
    trailing: Trailing,
) {
    if bounds.size.width == 0 {
        return;
    }
    fill_rounded_rect(canvas, bounds, bounds.size.height / 2, fill);
    let inset = row_inset_px(look);
    let trailing_width = match trailing {
        Trailing::Nothing => 0,
        Trailing::Chevron => look.px(CHEVRON_SIZE_REF_PX) + inset / 2,
        Trailing::Reserved { width_px } => width_px + inset / 2,
    };
    let text_width = bounds.size.width.saturating_sub(2 * inset + trailing_width);
    draw_row_lines(canvas, look, bounds, text, text_width);

    if trailing == Trailing::Chevron {
        let center = bounds.center();
        let chevron_x = bounds.top_left.x + bounds.size.width as i32 - inset as i32;
        draw_forward_chevron(
            canvas,
            look,
            Point::new(chevron_x, center.y),
            look.px(CHEVRON_SIZE_REF_PX),
            LIGHT_GRAY,
        );
    }
}

fn draw_row_lines<C: Canvas>(
    canvas: &mut C,
    look: &Look,
    bounds: Rectangle,
    text: &RowText<'_>,
    width_px: u32,
) {
    let center = bounds.center();
    let x = bounds.top_left.x + row_inset_px(look) as i32;
    let type_scale = look.type_scale;
    let Some(subtitle) = text.subtitle else {
        let at = Point::new(x, center.y);
        draw_fitted(
            canvas,
            type_scale.body,
            text.title,
            at,
            width_px,
            text.title_color,
        );
        return;
    };
    let half_pitch = look.px(ROW_LINE_PITCH_REF_PX) as i32 / 2;
    let title_at = Point::new(x, center.y - half_pitch);
    let subtitle_at = Point::new(x, center.y + half_pitch);
    draw_fitted(
        canvas,
        type_scale.body,
        text.title,
        title_at,
        width_px,
        text.title_color,
    );
    draw_fitted(
        canvas,
        type_scale.caption,
        subtitle,
        subtitle_at,
        width_px,
        text.subtitle_color,
    );
}

/// Draw `text` from `at` (left, vertically centred), cut short with an
/// ellipsis when it is wider than `width_px`.
pub fn draw_fitted<C: Canvas>(
    canvas: &mut C,
    font: &Font,
    text: &str,
    at: Point,
    width_px: u32,
    color: Rgb565,
) {
    let (shown, cut) = fit_text(font, text, width_px);
    let drawn = font.draw(canvas, shown, at, LEFT_MIDDLE, color);
    if cut {
        let after = Point::new(at.x + drawn as i32, at.y);
        font.draw(canvas, ELLIPSIS, after, LEFT_MIDDLE, color);
    }
}

/// The longest start of `text` that fits `width_px` in `font`, and whether
/// it was cut short (and so needs an ellipsis, which the width leaves room
/// for).
pub fn fit_text<'a>(font: &Font, text: &'a str, width_px: u32) -> (&'a str, bool) {
    if font.text_width(text) <= width_px {
        return (text, false);
    }
    let room = width_px.saturating_sub(font.text_width(ELLIPSIS));
    let mut used = 0;
    let mut end = 0;
    for (index, ch) in text.char_indices() {
        let advance = font.text_width(ch.encode_utf8(&mut [0; 4]));
        if used + advance > room {
            break;
        }
        used += advance;
        end = index + ch.len_utf8();
    }
    (&text[..end], true)
}

/// Show how far the list is scrolled, when it scrolls at all.
pub fn draw_scroll_indicator<C: Canvas>(canvas: &mut C, look: &Look, list: &ScrollList) {
    if !list.is_scrollable() {
        return;
    }
    let content = list.content_height_px().max(1);
    let shown_per_mille =
        (list.viewport().size.height * PER_MILLE / content).max(INDICATOR_MIN_THUMB_PER_MILLE);
    let travel_per_mille = PER_MILLE - shown_per_mille.min(PER_MILLE);
    let position_per_mille = list.offset_px() * travel_per_mille / list.max_offset_px().max(1);
    let thickness = look
        .px(INDICATOR_THICKNESS_REF_PX)
        .max(INDICATOR_MIN_THICKNESS_PX);
    if look.profile.is_round() {
        draw_round_indicator(canvas, look, thickness, position_per_mille, shown_per_mille);
    } else {
        let track = Rectangle::new(
            Point::new(
                look.profile.width_px() as i32
                    - (thickness + look.px(INDICATOR_EDGE_GAP_REF_PX)) as i32,
                list.viewport().top_left.y,
            ),
            Size::new(thickness, list.viewport().size.height),
        );
        let thumb_top = track.size.height * position_per_mille / PER_MILLE;
        let thumb = Rectangle::new(
            track.top_left + Point::new(0, thumb_top as i32),
            Size::new(thickness, track.size.height * shown_per_mille / PER_MILLE),
        );
        fill_rounded_rect(canvas, track, thickness / 2, COLOR_STROKE);
        fill_rounded_rect(canvas, thumb, thickness / 2, LIGHT_GRAY);
    }
}

fn draw_round_indicator<C: Canvas>(
    canvas: &mut C,
    look: &Look,
    thickness: u32,
    position_per_mille: u32,
    shown_per_mille: u32,
) {
    let radius = look.profile.diameter_px() / 2 - look.px(INDICATOR_EDGE_GAP_REF_PX);
    let span = INDICATOR_TRACK_DECIDEGREES as u32;
    let track = Arc {
        center: look.profile.center(),
        outer_radius_px: radius,
        thickness_px: thickness,
        start_decidegrees: INDICATOR_TRACK_START_DECIDEGREES,
        sweep_decidegrees: INDICATOR_TRACK_DECIDEGREES,
    };
    let thumb = Arc {
        start_decidegrees: INDICATOR_TRACK_START_DECIDEGREES
            + (span * position_per_mille / PER_MILLE) as i32,
        sweep_decidegrees: (span * shown_per_mille / PER_MILLE) as i32,
        ..track
    };
    stroke_arc(canvas, &track, COLOR_STROKE);
    stroke_arc(canvas, &thumb, LIGHT_GRAY);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::core::TouchPoint;
    use crate::ui::styling::TypeScale;

    const VIEWPORT_TOP: i32 = 100;
    const VIEWPORT_HEIGHT: u32 = 300;
    const ROW: u32 = 100;
    const GAP: u32 = 10;
    const SLOP: u32 = 20;

    fn list(rows: usize) -> ScrollList {
        let viewport = Rectangle::new(Point::new(0, VIEWPORT_TOP), Size::new(400, VIEWPORT_HEIGHT));
        ScrollList::new(viewport, ROW, GAP, SLOP, rows)
    }

    fn at(y: i32) -> TouchPoint {
        TouchPoint::new(200, y as u16)
    }

    #[test]
    fn a_list_that_fits_does_not_scroll() {
        let mut list = list(2);
        assert_eq!(list.content_height_px(), 2 * ROW + GAP);
        assert_eq!(list.max_offset_px(), 0);
        assert!(!list.scroll_to(50));
        assert_eq!(list.offset_px(), 0);
    }

    #[test]
    fn the_offset_is_clamped_to_both_ends() {
        let mut list = list(5);
        let max = 5 * (ROW + GAP) - GAP - VIEWPORT_HEIGHT;
        assert_eq!(list.max_offset_px(), max);
        assert!(list.scroll_to(i64::from(max) + 500));
        assert_eq!(list.offset_px(), max);
        assert!(list.scroll_to(-40));
        assert_eq!(list.offset_px(), 0);
    }

    #[test]
    fn removing_rows_pulls_the_offset_back_inside() {
        let mut list = list(8);
        list.scroll_to(i64::MAX);
        list.set_row_count(4);
        assert_eq!(list.offset_px(), list.max_offset_px());
    }

    #[test]
    fn rows_are_hit_on_the_row_and_not_in_the_gaps() {
        let mut list = list(5);
        assert_eq!(list.row_at(VIEWPORT_TOP), Some(0));
        assert_eq!(list.row_at(VIEWPORT_TOP + ROW as i32 - 1), Some(0));
        assert_eq!(list.row_at(VIEWPORT_TOP + ROW as i32 + 1), None, "gap");
        assert_eq!(list.row_at(VIEWPORT_TOP + (ROW + GAP) as i32), Some(1));
        assert_eq!(list.row_at(VIEWPORT_TOP - 1), None, "above the viewport");
        list.scroll_to(i64::from(ROW + GAP));
        assert_eq!(list.row_at(VIEWPORT_TOP), Some(1));
        assert_eq!(list.row_top(1), VIEWPORT_TOP);
    }

    #[test]
    fn visible_rows_follow_the_offset() {
        let mut list = list(6);
        assert_eq!(list.visible_rows(), 0..3);
        list.scroll_to(i64::from(ROW + GAP) + 5);
        assert_eq!(list.visible_rows(), 1..4);
        list.scroll_to(i64::MAX);
        assert_eq!(list.visible_rows().end, 6);
    }

    #[test]
    fn a_tap_without_movement_selects_the_pressed_row() {
        let mut list = list(5);
        let y = VIEWPORT_TOP + (ROW + GAP) as i32 + 10;
        assert_eq!(
            list.handle_touch(TouchEvent::Press(at(y))),
            ListGesture::None
        );
        assert_eq!(
            list.handle_touch(TouchEvent::Drag(at(y + 5))),
            ListGesture::None
        );
        assert_eq!(
            list.handle_touch(TouchEvent::Release(at(y + 5))),
            ListGesture::Tapped(1)
        );
    }

    #[test]
    fn a_drag_scrolls_and_selects_nothing() {
        let mut list = list(5);
        let y = VIEWPORT_TOP + 150;
        list.handle_touch(TouchEvent::Press(at(y)));
        assert_eq!(
            list.handle_touch(TouchEvent::Drag(at(y - 60))),
            ListGesture::Scrolled
        );
        assert_eq!(list.offset_px(), 60);
        assert_eq!(
            list.handle_touch(TouchEvent::Release(at(y - 80))),
            ListGesture::Scrolled
        );
        assert_eq!(list.offset_px(), 80);
    }

    #[test]
    fn a_swipe_whose_drags_were_lost_still_scrolls_on_release() {
        let mut list = list(5);
        let y = VIEWPORT_TOP + 150;
        list.handle_touch(TouchEvent::Press(at(y)));
        assert_eq!(
            list.handle_touch(TouchEvent::Release(at(y - 100))),
            ListGesture::Scrolled
        );
        assert_eq!(list.offset_px(), 100);
    }

    #[test]
    fn a_touch_that_starts_outside_the_viewport_is_left_to_the_page() {
        let mut list = list(5);
        list.handle_touch(TouchEvent::Press(at(VIEWPORT_TOP - 10)));
        assert_eq!(
            list.handle_touch(TouchEvent::Drag(at(VIEWPORT_TOP + 100))),
            ListGesture::None
        );
        assert_eq!(
            list.handle_touch(TouchEvent::Release(at(VIEWPORT_TOP + 100))),
            ListGesture::None
        );
        assert_eq!(list.offset_px(), 0);
    }

    #[test]
    fn a_release_after_a_lost_one_does_not_select() {
        let mut list = list(5);
        let y = VIEWPORT_TOP + 10;
        list.handle_touch(TouchEvent::Press(at(y)));
        // The release of that touch never arrived; the next touch starts over.
        list.handle_touch(TouchEvent::Press(at(y + 120)));
        assert_eq!(
            list.handle_touch(TouchEvent::Release(at(y + 120))),
            ListGesture::Tapped(1)
        );
        assert_eq!(
            list.handle_touch(TouchEvent::Release(at(y + 120))),
            ListGesture::None
        );
    }

    #[test]
    fn rows_stay_inside_the_glass_of_a_round_panel_wherever_they_scroll() {
        let profile = DisplayProfile::ROUND_466;
        let look = Look::new(profile);
        let mut list = ScrollList::below_header(&look, 8);
        let margin = look.px(ROW_SIDE_MARGIN_REF_PX);
        for offset in (0..=list.max_offset_px()).step_by(37) {
            list.scroll_to(i64::from(offset));
            for index in list.visible_rows() {
                let row = list.row_bounds(index, &profile, margin);
                let top = row.top_left.y.max(list.viewport().top_left.y);
                let bottom = (row.top_left.y + row.size.height as i32)
                    .min(list.viewport().top_left.y + list.viewport().size.height as i32)
                    - 1;
                for y in [top, bottom] {
                    assert!(profile.is_visible(Point::new(row.top_left.x, y)));
                    let right = row.top_left.x + row.size.width as i32 - 1;
                    assert!(profile.is_visible(Point::new(right, y)));
                }
            }
        }
    }

    #[test]
    fn rows_are_a_full_touch_target_on_the_amoled() {
        let look = Look::new(DisplayProfile::ROUND_466);
        let list = ScrollList::below_header(&look, 3);
        assert!(list.row_height_px() >= crate::ui::kit::TOUCH_TARGET_REF_PX);
    }

    #[test]
    fn text_too_wide_is_cut_with_room_for_the_ellipsis() {
        let font = TypeScale::LARGE.body;
        let text = "A network with a very long name indeed";
        let width = font.text_width("A network");
        let (shown, cut) = fit_text(font, text, width);
        assert!(cut);
        assert!(font.text_width(shown) + font.text_width(ELLIPSIS) <= width);
        assert_eq!(fit_text(font, "Short", width), ("Short", false));
    }
}
