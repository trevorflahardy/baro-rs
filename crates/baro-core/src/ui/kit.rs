//! Shared visual vocabulary of the pages: the header, chips and line icons.
//!
//! Pages compose these instead of drawing their own variants, so the product
//! looks like one thing. Sizes are given at the reference panel (the 466 px
//! AMOLED) and scaled to the panel in use by [`Look::px`].

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::display_profile::DisplayProfile;
use crate::ui::gfx::{CENTERED, Canvas, Font, fill_circle, fill_rounded_rect, stroke_line};
use crate::ui::styling::{LIGHT_GRAY, TypeScale, WHITE};

/// Shortest side of the panel the reference sizes are drawn for.
const REFERENCE_SIDE_PX: u32 = 466;

/// Horizontal padding of a chip, as a fraction of its text height.
const CHIP_PAD_X_NUMERATOR: u32 = 5;
const CHIP_PAD_X_DENOMINATOR: u32 = 4;
/// Height of a chip relative to the cap height of its text.
const CHIP_HEIGHT_NUMERATOR: u32 = 5;
const CHIP_HEIGHT_DENOMINATOR: u32 = 2;

/// Stroke of line icons at the reference panel.
const ICON_STROKE_REF_PX: u32 = 4;
const ICON_MIN_STROKE_PX: u32 = 2;

/// Centre of the page header below the top edge, at the reference panel.
const HEADER_CENTER_REF_PX: u32 = 60;
/// Smallest side of anything meant to be touched: 9 mm on the reference
/// panel (466 px across 36.35 mm).
pub const TOUCH_TARGET_REF_PX: u32 = 116;
/// Height of the band at the top of a page that acts as the back target.
const HEADER_TOUCH_REF_PX: u32 = TOUCH_TARGET_REF_PX;
/// Space between the back chevron and the title, relative to cap height.
const HEADER_CHEVRON_GAP_CAPS: i32 = 1;

/// Dots in the "more" glyph.
const MORE_DOT_COUNT: i32 = 3;

/// Panel geometry plus the type scale that suits it.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub profile: DisplayProfile,
    pub type_scale: TypeScale,
}

impl Look {
    pub const fn new(profile: DisplayProfile) -> Self {
        Self {
            profile,
            type_scale: TypeScale::for_profile(&profile),
        }
    }

    /// A length given for the reference panel, scaled to this one.
    pub const fn px(&self, reference_px: u32) -> u32 {
        reference_px * self.profile.diameter_px() / REFERENCE_SIDE_PX
    }

    /// As [`Self::px`], for signed offsets.
    pub const fn offset(&self, reference_px: i32) -> i32 {
        reference_px * self.profile.diameter_px() as i32 / REFERENCE_SIDE_PX as i32
    }

    /// Stroke width for line icons.
    pub fn icon_stroke(&self) -> u32 {
        self.px(ICON_STROKE_REF_PX).max(ICON_MIN_STROKE_PX)
    }
}

impl Look {
    /// Row the page header is centred on.
    pub fn header_center(&self) -> Point {
        let y = self.px(HEADER_CENTER_REF_PX) as i32;
        Point::new(self.profile.center().x, y)
    }

    /// Band at the top of the page that a header occupies and, on pages
    /// with a back chevron, the area that goes back when touched.
    pub fn header_zone(&self) -> Rectangle {
        let height = self.px(HEADER_TOUCH_REF_PX);
        Rectangle::new(
            Point::zero(),
            Size::new(self.profile.width_px() as u32, height),
        )
    }

    /// First row below the header that page content may use.
    pub fn content_top(&self) -> i32 {
        self.header_zone().size.height as i32
    }
}

/// The page title, centred in the header, with a back chevron before it
/// when the page has somewhere to go back to.
pub fn draw_header<C: Canvas>(canvas: &mut C, look: &Look, title: &str, back: bool) {
    let font = look.type_scale.title;
    let center = look.header_center();
    let cap = font.cap_height_px;
    let chevron_room = if back {
        cap * (1 + HEADER_CHEVRON_GAP_CAPS)
    } else {
        0
    };
    let text_center = Point::new(center.x + chevron_room / 2, center.y);
    let width = font.draw(canvas, title, text_center, CENTERED, WHITE) as i32;
    if back {
        let chevron = Point::new(text_center.x - width / 2 - chevron_room + cap / 2, center.y);
        draw_back_chevron(canvas, look, chevron, cap as u32, LIGHT_GRAY);
    }
}

/// A pill-shaped label centred on `center`. Returns the area it covers.
pub fn draw_chip<C: Canvas>(
    canvas: &mut C,
    center: Point,
    text: &str,
    font: &Font,
    text_color: Rgb565,
    fill: Rgb565,
) -> Rectangle {
    let cap = font.cap_height_px as u32;
    let height = cap * CHIP_HEIGHT_NUMERATOR / CHIP_HEIGHT_DENOMINATOR;
    let pad_x = cap * CHIP_PAD_X_NUMERATOR / CHIP_PAD_X_DENOMINATOR;
    let width = font.text_width(text) + 2 * pad_x;
    let rect = Rectangle::with_center(center, Size::new(width, height));
    fill_rounded_rect(canvas, rect, height / 2, fill);
    font.draw(canvas, text, center, CENTERED, text_color);
    rect
}

/// A "<" chevron, `size_px` tall, centred on `center`.
pub fn draw_back_chevron<C: Canvas>(
    canvas: &mut C,
    look: &Look,
    center: Point,
    size_px: u32,
    color: Rgb565,
) {
    let half = size_px as i32 / 2;
    let tip = Point::new(center.x - half / 2, center.y);
    let stroke = look.icon_stroke();
    stroke_line(
        canvas,
        Point::new(center.x + half / 2, center.y - half),
        tip,
        stroke,
        color,
    );
    stroke_line(
        canvas,
        tip,
        Point::new(center.x + half / 2, center.y + half),
        stroke,
        color,
    );
}

/// A ">" chevron, `size_px` tall, centred on `center`.
pub fn draw_forward_chevron<C: Canvas>(
    canvas: &mut C,
    look: &Look,
    center: Point,
    size_px: u32,
    color: Rgb565,
) {
    let half = size_px as i32 / 2;
    let tip = Point::new(center.x + half / 2, center.y);
    let stroke = look.icon_stroke();
    stroke_line(
        canvas,
        Point::new(center.x - half / 2, center.y - half),
        tip,
        stroke,
        color,
    );
    stroke_line(
        canvas,
        tip,
        Point::new(center.x - half / 2, center.y + half),
        stroke,
        color,
    );
}

/// Three dots in a row: "more lives here" (settings).
pub fn draw_more_dots<C: Canvas>(canvas: &mut C, center: Point, dot_radius_px: u32, color: Rgb565) {
    let pitch = dot_radius_px as i32 * 4;
    for index in 0..MORE_DOT_COUNT {
        let x = center.x + (index - MORE_DOT_COUNT / 2) * pitch;
        fill_circle(canvas, Point::new(x, center.y), dot_radius_px, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framebuffer::FrameBuffer;
    use crate::ui::styling::COLOR_FOREGROUND;

    #[test]
    fn reference_lengths_scale_with_the_panel() {
        let large = Look::new(DisplayProfile::ROUND_466);
        let small = Look::new(DisplayProfile::ROUND_240);
        assert_eq!(large.px(100), 100);
        assert_eq!(small.px(466), 240);
        assert_eq!(small.offset(-466), -240);
    }

    #[test]
    fn chip_wraps_its_text() {
        let look = Look::new(DisplayProfile::ROUND_466);
        let mut canvas = FrameBuffer::new(&look.profile);
        let font = look.type_scale.strong;
        let center = Point::new(233, 233);
        let rect = draw_chip(&mut canvas, center, "Good", font, WHITE, COLOR_FOREGROUND);
        assert!(rect.size.width > font.text_width("Good"));
        assert!(rect.size.height > font.cap_height_px as u32);
        assert_eq!(rect.center(), center);
    }
}
