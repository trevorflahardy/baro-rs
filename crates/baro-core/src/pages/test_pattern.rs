//! Test pattern: one screen that shows whether the panel and the touch
//! controller are wired and configured the way the firmware believes.
//!
//! | What to look at | What it proves |
//! |---|---|
//! | White ring on the outermost pixels, green ring inside it | Panel size, column/row offset, window alignment: a shifted image cuts the white ring on one side |
//! | Arrow and "TOP", "LEFT", "RIGHT" | Orientation and mirroring |
//! | Bars labelled R G B W | Colour order and bit depth |
//! | Grey ramp | Every step distinct, no banding or inversion |
//! | Yellow marker and the x/y readout | Touch axes, their direction and scale |
//!
//! The marker follows a finger pressed or dragged on the pattern and stays
//! where the finger left. Pressing the marked exit zone leaves the page; a
//! drag that wanders into the zone does not.

use core::fmt::Write;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, PrimitiveStyle, Rectangle};
use heapless::String;

use crate::display_profile::{DisplayProfile, DisplayShape};
use crate::pages::page::Page;
use crate::ui::core::{Action, PageEvent, PageId, TouchEvent, TouchPoint};
use crate::ui::gfx::{Arc, CENTERED, Canvas, fill_circle, fill_rounded_rect, stroke_arc};
use crate::ui::gfx::{stroke_line, trig::FULL_TURN_DECIDEGREES};
use crate::ui::kit::{Look, TOUCH_TARGET_REF_PX, draw_back_chevron};
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND, LIGHT_GRAY, WHITE};

const PAGE_TITLE: &str = "Test pattern";

const LABEL_TOP: &str = "TOP";
const LABEL_LEFT: &str = "LEFT";
const LABEL_RIGHT: &str = "RIGHT";
const LABEL_EXIT: &str = "Exit";
const HINT_TOUCH: &str = "Touch the pattern";

/// Fully saturated primaries: a swapped colour order or a missing bit shows.
const EDGE_RING_COLOR: Rgb565 = Rgb565::WHITE;
const INSET_RING_COLOR: Rgb565 = Rgb565::GREEN;
const MARKER_COLOR: Rgb565 = Rgb565::YELLOW;

/// A colour bar and the letter under it.
const COLOR_BARS: [(Rgb565, &str); 4] = [
    (Rgb565::RED, "R"),
    (Rgb565::GREEN, "G"),
    (Rgb565::BLUE, "B"),
    (Rgb565::WHITE, "W"),
];

/// Width of the two rings: one pixel, so a single lost row or column shows.
const RING_STROKE_PX: u32 = 1;
/// Distance of the inner ring from the edge of the glass.
const INSET_RING_REF_PX: u32 = 10;

// Vertical positions at the reference panel, from the top edge.
const ARROW_TIP_REF_PX: u32 = 20;
const ARROW_TAIL_REF_PX: u32 = 44;
const ARROW_HEAD_REF_PX: u32 = 11;
const ARROW_STROKE_REF_PX: u32 = 4;
const ARROW_MIN_STROKE_PX: u32 = 2;
const TOP_LABEL_CENTER_REF_PX: u32 = 64;
const BARS_TOP_REF_PX: u32 = 86;
const BAR_HEIGHT_REF_PX: u32 = 48;
const BAR_WIDTH_REF_PX: u32 = 56;
const BAR_GAP_REF_PX: u32 = 10;
const BAR_LABEL_CENTER_REF_PX: u32 = 152;
const RAMP_TOP_REF_PX: u32 = 172;
const RAMP_HEIGHT_REF_PX: u32 = 24;
const RAMP_STEP_WIDTH_REF_PX: u32 = 18;
const READOUT_CENTER_REF_PX: u32 = 286;
const EXIT_TOP_REF_PX: u32 = 308;

/// Steps of the grey ramp, black to white.
const RAMP_STEPS: u32 = 16;
/// Largest value of the red and blue channels of an `Rgb565` pixel.
const MAX_RED_BLUE: u32 = 31;
/// Largest value of the green channel of an `Rgb565` pixel.
const MAX_GREEN: u32 = 63;

/// Half-length of the centre cross.
const CROSS_ARM_REF_PX: u32 = 20;
const CROSS_STROKE_PX: u32 = 1;
/// Centre of the side labels from the left and right edge.
const SIDE_LABEL_INSET_REF_PX: u32 = 72;

const EXIT_WIDTH_REF_PX: u32 = 200;
const EXIT_HEIGHT_REF_PX: u32 = TOUCH_TARGET_REF_PX;
const EXIT_CHEVRON_SIZE_REF_PX: u32 = 22;
/// Space between the exit chevron and its label.
const EXIT_CHEVRON_GAP_REF_PX: u32 = 16;

const MARKER_RADIUS_REF_PX: u32 = 18;
const MARKER_STROKE_REF_PX: u32 = 3;
const MARKER_MIN_RADIUS_PX: u32 = 6;
const MARKER_MIN_STROKE_PX: u32 = 2;
/// The exact pixel reported, in the middle of the marker.
const MARKER_DOT_RADIUS_PX: u32 = 1;
const MARKER_LINE_STROKE_PX: u32 = 1;

/// Display and touch test pattern.
pub struct TestPatternPage {
    look: Look,
    /// Where the finger was last reported.
    last_touch: Option<TouchPoint>,
    /// Whether the touch in progress began on the pattern.
    tracking: bool,
    dirty: bool,
}

impl TestPatternPage {
    pub fn new(profile: DisplayProfile) -> Self {
        Self {
            look: Look::new(profile),
            last_touch: None,
            tracking: false,
            dirty: true,
        }
    }

    fn y(&self, reference_px: u32) -> i32 {
        self.look.px(reference_px) as i32
    }

    fn center_x(&self) -> i32 {
        self.look.profile.center().x
    }

    /// The marked area that leaves the page when pressed.
    fn exit_zone(&self) -> Rectangle {
        let size = Size::new(
            self.look.px(EXIT_WIDTH_REF_PX),
            self.look.px(EXIT_HEIGHT_REF_PX),
        );
        let left = self.center_x() - size.width as i32 / 2;
        Rectangle::new(Point::new(left, self.y(EXIT_TOP_REF_PX)), size)
    }

    fn bar_bounds(&self, index: usize) -> Rectangle {
        let width = self.look.px(BAR_WIDTH_REF_PX);
        let pitch = width + self.look.px(BAR_GAP_REF_PX);
        let total = pitch * COLOR_BARS.len() as u32 - self.look.px(BAR_GAP_REF_PX);
        let left = self.center_x() - total as i32 / 2 + (index as u32 * pitch) as i32;
        Rectangle::new(
            Point::new(left, self.y(BARS_TOP_REF_PX)),
            Size::new(width, self.look.px(BAR_HEIGHT_REF_PX)),
        )
    }

    fn ramp_bounds(&self) -> Rectangle {
        let step = self.look.px(RAMP_STEP_WIDTH_REF_PX).max(1);
        let width = step * RAMP_STEPS;
        Rectangle::new(
            Point::new(self.center_x() - width as i32 / 2, self.y(RAMP_TOP_REF_PX)),
            Size::new(width, self.look.px(RAMP_HEIGHT_REF_PX)),
        )
    }

    fn side_label_center(&self, right: bool) -> Point {
        let inset = self.look.px(SIDE_LABEL_INSET_REF_PX) as i32;
        let profile = self.look.profile;
        let x = if right {
            profile.width_px() as i32 - inset
        } else {
            inset
        };
        Point::new(x, profile.center().y)
    }

    /// The outermost visible pixel of every row and column: on a round panel
    /// the circle of the glass, on a rectangular one its border.
    fn draw_edge_ring<D: Canvas>(&self, display: &mut D) {
        let profile = self.look.profile;
        let span = |y: i32| profile.visible_span(y, y);
        for y in 0..profile.height_px() as i32 {
            let Some((first, end)) = span(y) else {
                continue;
            };
            // Columns the rows above and below both cover; a pixel outside
            // them has no visible neighbour on one side, so it is the edge.
            let (covered_first, covered_end) = match (span(y - 1), span(y + 1)) {
                (Some(above), Some(below)) => (above.0.max(below.0), above.1.min(below.1)),
                _ => (end, first),
            };
            let stroke = RING_STROKE_PX as i32;
            let left_end = covered_first.max(first + stroke).min(end);
            let right_start = covered_end.min(end - stroke).max(first);
            display.fill_row(first, left_end, y, EDGE_RING_COLOR);
            display.fill_row(right_start, end, y, EDGE_RING_COLOR);
        }
    }

    /// A ring that should be whole and evenly spaced from the edge ring.
    fn draw_inset_ring<D: Canvas>(&self, display: &mut D) -> Result<(), D::Error> {
        let profile = self.look.profile;
        let inset = self.look.px(INSET_RING_REF_PX);
        let style = PrimitiveStyle::with_stroke(INSET_RING_COLOR, RING_STROKE_PX);
        let top_left = Point::new(inset as i32, inset as i32);
        match profile.shape() {
            DisplayShape::Round => {
                let diameter = profile.diameter_px().saturating_sub(2 * inset);
                Circle::new(top_left, diameter)
                    .into_styled(style)
                    .draw(display)
            }
            DisplayShape::Rectangular => {
                let size = profile.size().saturating_sub(Size::new_equal(2 * inset));
                Rectangle::new(top_left, size)
                    .into_styled(style)
                    .draw(display)
            }
        }
    }

    /// An arrow at the top edge pointing up, with "TOP" under it.
    fn draw_top_mark<D: Canvas>(&self, display: &mut D) {
        let x = self.center_x();
        let tip = Point::new(x, self.y(ARROW_TIP_REF_PX));
        let head = self.look.px(ARROW_HEAD_REF_PX) as i32;
        let stroke = self.look.px(ARROW_STROKE_REF_PX).max(ARROW_MIN_STROKE_PX);
        stroke_line(
            display,
            tip,
            Point::new(x, self.y(ARROW_TAIL_REF_PX)),
            stroke,
            WHITE,
        );
        for side in [-head, head] {
            let barb = Point::new(x + side, tip.y + head);
            stroke_line(display, tip, barb, stroke, WHITE);
        }
        self.look.type_scale.strong.draw(
            display,
            LABEL_TOP,
            Point::new(x, self.y(TOP_LABEL_CENTER_REF_PX)),
            CENTERED,
            WHITE,
        );
    }

    fn draw_color_bars<D: Canvas>(&self, display: &mut D) -> Result<(), D::Error> {
        let font = self.look.type_scale.caption;
        for (index, (color, label)) in COLOR_BARS.iter().enumerate() {
            let bounds = self.bar_bounds(index);
            display.fill_solid(&bounds, *color)?;
            let label_at = Point::new(bounds.center().x, self.y(BAR_LABEL_CENTER_REF_PX));
            font.draw(display, label, label_at, CENTERED, WHITE);
        }
        Ok(())
    }

    /// Grey level of ramp step `step`: black first, white last. Green has
    /// one more bit than red and blue, so it is derived from them to keep
    /// every step neutral.
    fn ramp_color(step: u32) -> Rgb565 {
        let red_blue = step * MAX_RED_BLUE / (RAMP_STEPS - 1);
        let green = red_blue * MAX_GREEN / MAX_RED_BLUE;
        Rgb565::new(red_blue as u8, green as u8, red_blue as u8)
    }

    fn draw_grey_ramp<D: Canvas>(&self, display: &mut D) -> Result<(), D::Error> {
        let bounds = self.ramp_bounds();
        let step_width = bounds.size.width / RAMP_STEPS;
        for step in 0..RAMP_STEPS {
            let left = bounds.top_left.x + (step * step_width) as i32;
            let area = Rectangle::new(
                Point::new(left, bounds.top_left.y),
                Size::new(step_width, bounds.size.height),
            );
            display.fill_solid(&area, Self::ramp_color(step))?;
        }
        Ok(())
    }

    fn draw_center_cross<D: Canvas>(&self, display: &mut D) -> Result<(), D::Error> {
        let center = self.look.profile.center();
        let arm = self.look.px(CROSS_ARM_REF_PX) as i32;
        let length = 2 * arm as u32 + 1;
        let horizontal = Rectangle::new(
            Point::new(center.x - arm, center.y),
            Size::new(length, CROSS_STROKE_PX),
        );
        let vertical = Rectangle::new(
            Point::new(center.x, center.y - arm),
            Size::new(CROSS_STROKE_PX, length),
        );
        display.fill_solid(&horizontal, WHITE)?;
        display.fill_solid(&vertical, WHITE)
    }

    fn draw_side_labels<D: Canvas>(&self, display: &mut D) {
        let font = self.look.type_scale.caption;
        for (label, right) in [(LABEL_LEFT, false), (LABEL_RIGHT, true)] {
            font.draw(
                display,
                label,
                self.side_label_center(right),
                CENTERED,
                LIGHT_GRAY,
            );
        }
    }

    fn readout_text(&self) -> String<24> {
        let mut text = String::new();
        match self.last_touch {
            Some(point) => {
                let _ = write!(text, "x {}  y {}", point.x, point.y);
            }
            None => {
                let _ = text.push_str(HINT_TOUCH);
            }
        }
        text
    }

    fn draw_readout<D: Canvas>(&self, display: &mut D) {
        let at = Point::new(self.center_x(), self.y(READOUT_CENTER_REF_PX));
        let color = if self.last_touch.is_some() {
            MARKER_COLOR
        } else {
            LIGHT_GRAY
        };
        self.look
            .type_scale
            .caption
            .draw(display, &self.readout_text(), at, CENTERED, color);
    }

    fn draw_exit_zone<D: Canvas>(&self, display: &mut D) {
        let zone = self.exit_zone();
        fill_rounded_rect(display, zone, zone.size.height / 2, COLOR_FOREGROUND);

        let font = self.look.type_scale.strong;
        let chevron_size = self.look.px(EXIT_CHEVRON_SIZE_REF_PX);
        let gap = self.look.px(EXIT_CHEVRON_GAP_REF_PX) as i32;
        let center = zone.center();
        let text_center = Point::new(center.x + gap, center.y);
        let width = font.draw(display, LABEL_EXIT, text_center, CENTERED, WHITE) as i32;
        let chevron = Point::new(text_center.x - width / 2 - gap, center.y);
        draw_back_chevron(display, &self.look, chevron, chevron_size, LIGHT_GRAY);
    }

    /// Lines across the whole panel through the touch point, a ring around
    /// it and the reported pixel itself.
    fn draw_marker<D: Canvas>(&self, display: &mut D, touch: TouchPoint) -> Result<(), D::Error> {
        let profile = self.look.profile;
        let point = touch.to_point();
        let across = Rectangle::new(
            Point::new(0, point.y),
            Size::new(u32::from(profile.width_px()), MARKER_LINE_STROKE_PX),
        );
        let down = Rectangle::new(
            Point::new(point.x, 0),
            Size::new(MARKER_LINE_STROKE_PX, u32::from(profile.height_px())),
        );
        display.fill_solid(&across, MARKER_COLOR)?;
        display.fill_solid(&down, MARKER_COLOR)?;

        let ring = Arc {
            center: point,
            outer_radius_px: self.look.px(MARKER_RADIUS_REF_PX).max(MARKER_MIN_RADIUS_PX),
            thickness_px: self.look.px(MARKER_STROKE_REF_PX).max(MARKER_MIN_STROKE_PX),
            start_decidegrees: 0,
            sweep_decidegrees: FULL_TURN_DECIDEGREES,
        };
        stroke_arc(display, &ring, MARKER_COLOR);
        fill_circle(display, point, MARKER_DOT_RADIUS_PX, MARKER_COLOR);
        Ok(())
    }
}

impl Page for TestPatternPage {
    fn id(&self) -> PageId {
        PageId::TestPattern
    }

    fn title(&self) -> &str {
        PAGE_TITLE
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        match event {
            TouchEvent::Press(point) => {
                if self.exit_zone().contains(point.to_point()) {
                    self.tracking = false;
                    return Some(Action::GoBack);
                }
                self.tracking = true;
                self.last_touch = Some(point);
                self.dirty = true;
            }
            TouchEvent::Drag(point) if self.tracking => {
                self.last_touch = Some(point);
                self.dirty = true;
            }
            TouchEvent::Drag(_) => {}
            TouchEvent::Release(_) => self.tracking = false,
        }
        None
    }

    fn update(&mut self) {}

    fn on_event(&mut self, _event: &PageEvent) -> bool {
        false
    }

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        self.draw_inset_ring(display)?;
        self.draw_edge_ring(display);
        self.draw_top_mark(display);
        self.draw_color_bars(display)?;
        self.draw_grey_ramp(display)?;
        self.draw_center_cross(display)?;
        self.draw_side_labels(display);
        self.draw_exit_zone(display);
        self.draw_readout(display);
        if let Some(touch) = self.last_touch {
            self.draw_marker(display, touch)?;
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
    use crate::framebuffer::FrameBuffer;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

    fn touch(point: Point) -> TouchPoint {
        TouchPoint::new(point.x as u16, point.y as u16)
    }

    fn corners(rect: Rectangle) -> [Point; 4] {
        let bottom_right = rect.bottom_right().expect("rectangle is not empty");
        [
            rect.top_left,
            Point::new(bottom_right.x, rect.top_left.y),
            Point::new(rect.top_left.x, bottom_right.y),
            bottom_right,
        ]
    }

    fn drawn(page: &mut TestPatternPage) -> FrameBuffer {
        let mut canvas = FrameBuffer::new(&page.look.profile);
        let _ = page.draw_page(&mut canvas);
        canvas
    }

    #[test]
    fn every_block_of_the_pattern_is_inside_the_glass() {
        for profile in PROFILES {
            let page = TestPatternPage::new(profile);
            let mut blocks = heapless::Vec::<Rectangle, 8>::new();
            for index in 0..COLOR_BARS.len() {
                let _ = blocks.push(page.bar_bounds(index));
            }
            let _ = blocks.push(page.ramp_bounds());
            let _ = blocks.push(page.exit_zone());
            for block in blocks {
                for corner in corners(block) {
                    assert!(profile.is_visible(corner), "{profile:?} {block:?}");
                }
            }

            let font = page.look.type_scale.caption;
            for (label, right) in [(LABEL_LEFT, false), (LABEL_RIGHT, true)] {
                let center = page.side_label_center(right);
                let half_width = font.text_width(label) as i32 / 2;
                for x in [center.x - half_width, center.x + half_width] {
                    assert!(profile.is_visible(Point::new(x, center.y)), "{profile:?}");
                }
            }
        }
    }

    #[test]
    fn the_edge_ring_is_on_the_outermost_visible_pixels() {
        for profile in PROFILES {
            let mut page = TestPatternPage::new(profile);
            let canvas = drawn(&mut page);
            let center = profile.center();
            let last_x = profile.width_px() as i32 - 1;
            let last_y = profile.height_px() as i32 - 1;
            for edge in [
                Point::new(0, center.y),
                Point::new(last_x, center.y),
                Point::new(center.x, 0),
                Point::new(center.x, last_y),
            ] {
                assert_eq!(canvas.pixel(edge), EDGE_RING_COLOR, "{profile:?} {edge:?}");
            }
            // One pixel wide: the next pixel inwards is not part of it.
            assert_ne!(canvas.pixel(Point::new(1, center.y)), EDGE_RING_COLOR);
        }
    }

    #[test]
    fn the_edge_ring_is_closed_on_a_round_panel() {
        let profile = DisplayProfile::ROUND_466;
        let mut page = TestPatternPage::new(profile);
        let canvas = drawn(&mut page);
        for y in 0..profile.height_px() as i32 {
            let (first, end) = profile.visible_span(y, y).expect("every row is visible");
            assert_eq!(canvas.pixel(Point::new(first, y)), EDGE_RING_COLOR);
            assert_eq!(canvas.pixel(Point::new(end - 1, y)), EDGE_RING_COLOR);
        }
    }

    #[test]
    fn the_colour_bars_are_the_pure_primaries() {
        let mut page = TestPatternPage::new(DisplayProfile::ROUND_466);
        let canvas = drawn(&mut page);
        for (index, (color, _)) in COLOR_BARS.iter().enumerate() {
            assert_eq!(canvas.pixel(page.bar_bounds(index).center()), *color);
        }
    }

    #[test]
    fn the_ramp_runs_from_black_to_white_without_repeating_a_step() {
        assert_eq!(TestPatternPage::ramp_color(0), Rgb565::BLACK);
        assert_eq!(TestPatternPage::ramp_color(RAMP_STEPS - 1), Rgb565::WHITE);
        for step in 1..RAMP_STEPS {
            assert_ne!(
                TestPatternPage::ramp_color(step),
                TestPatternPage::ramp_color(step - 1)
            );
        }
    }

    #[test]
    fn the_marker_follows_the_finger_and_stays_where_it_left() {
        let profile = DisplayProfile::ROUND_466;
        let mut page = TestPatternPage::new(profile);
        assert_eq!(page.readout_text().as_str(), HINT_TOUCH);

        let center = profile.center();
        page.mark_clean();
        assert_eq!(page.handle_touch(TouchEvent::Press(touch(center))), None);
        assert!(page.is_dirty());

        let moved = TouchPoint::new(120, 200);
        assert_eq!(page.handle_touch(TouchEvent::Drag(moved)), None);
        assert_eq!(page.handle_touch(TouchEvent::Release(moved)), None);
        assert_eq!(page.readout_text().as_str(), "x 120  y 200");

        let canvas = drawn(&mut page);
        assert_eq!(canvas.pixel(moved.to_point()), MARKER_COLOR);
    }

    #[test]
    fn pressing_the_exit_zone_leaves_and_does_not_move_the_marker() {
        for profile in PROFILES {
            let mut page = TestPatternPage::new(profile);
            let exit = touch(page.exit_zone().center());
            assert_eq!(
                page.handle_touch(TouchEvent::Press(exit)),
                Some(Action::GoBack),
                "{profile:?}"
            );
            assert_eq!(page.last_touch, None);
        }
    }

    #[test]
    fn a_drag_into_the_exit_zone_does_not_leave() {
        let profile = DisplayProfile::ROUND_466;
        let mut page = TestPatternPage::new(profile);
        let exit = touch(page.exit_zone().center());
        page.handle_touch(TouchEvent::Press(touch(profile.center())));
        assert_eq!(page.handle_touch(TouchEvent::Drag(exit)), None);
        assert_eq!(page.handle_touch(TouchEvent::Release(exit)), None);
        assert_eq!(page.last_touch, Some(exit));
    }

    #[test]
    fn the_exit_zone_is_a_full_touch_target_on_the_amoled() {
        let page = TestPatternPage::new(DisplayProfile::ROUND_466);
        let zone = page.exit_zone();
        assert!(zone.size.height >= TOUCH_TARGET_REF_PX);
        assert!(zone.size.width >= TOUCH_TARGET_REF_PX);
    }
}
