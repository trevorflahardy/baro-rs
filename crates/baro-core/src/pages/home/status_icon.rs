//! Shape-coded quality marks for the outdoor home page.
//!
//! Colour alone does not separate "fine" from "needs attention" for every
//! viewer, so the two are drawn as different shapes: a dot when all is well,
//! a warning triangle when a reading wants attention.

use embedded_graphics::prelude::*;

use crate::metrics::QualityLevel;
use crate::ui::gfx::{Canvas, fill_circle, stroke_line};

/// Stroke of the triangle outline relative to the icon's size.
const TRIANGLE_STROKE_DIVISOR: u32 = 5;
const MIN_TRIANGLE_STROKE_PX: u32 = 2;

/// Whether `quality` should be flagged to the user.
pub(super) fn needs_attention(quality: QualityLevel) -> bool {
    matches!(quality, QualityLevel::Poor | QualityLevel::Bad)
}

/// Draw the mark for `quality`, `size_px` across, centred on `center`.
pub(super) fn draw_status_icon<D: Canvas>(
    display: &mut D,
    quality: QualityLevel,
    center: Point,
    size_px: u32,
) {
    let color = quality.foreground_color();
    let half = size_px as i32 / 2;
    if !needs_attention(quality) {
        fill_circle(display, center, half as u32, color);
        return;
    }

    let stroke = (size_px / TRIANGLE_STROKE_DIVISOR).max(MIN_TRIANGLE_STROKE_PX);
    let apex = center + Point::new(0, -half);
    let right = center + Point::new(half, half);
    let left = center + Point::new(-half, half);
    for (from, to) in [(apex, right), (right, left), (left, apex)] {
        stroke_line(display, from, to, stroke, color);
    }
    // A short stem stands in for the exclamation mark.
    stroke_line(
        display,
        center + Point::new(0, -half / 4),
        center + Point::new(0, half / 4),
        stroke,
        color,
    );
}
