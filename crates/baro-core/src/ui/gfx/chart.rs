//! Anti-aliased graph strokes and the gradient that fills beneath them.
//!
//! A time series is a function of x, so it is rendered column by column: for
//! each pixel column the curve's height is interpolated to a sixteenth of a
//! pixel and the stroke covers a vertical span around it, widened by the local
//! slope so the line keeps a constant visual weight. The pixels at either end
//! of the span are blended by how much of them the stroke covers.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;

use super::blend::{OPAQUE, scale_alpha};
use super::canvas::Canvas;
use crate::diagnostics::render_profile::{self, Section};

/// Sub-pixel units per pixel for [`CurvePoint`] coordinates.
pub const SUBPIXELS_PER_PX: i32 = 16;
const HALF_PX: i32 = SUBPIXELS_PER_PX / 2;
const ALPHA_PER_SUB: i32 = (OPAQUE as i32 + 1) / SUBPIXELS_PER_PX;

/// Fractional bits of a slope.
const SLOPE_SHIFT: u32 = 8;
const SLOPE_ONE: i64 = 1 << SLOPE_SHIFT;
/// Steepest slope the stroke widens for; beyond this the span would smear a
/// near-vertical step across the whole plot.
const MAX_SLOPE: i64 = 6 * SLOPE_ONE;

/// A point of a curve in screen space, in sixteenths of a pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurvePoint {
    pub x: i32,
    pub y: i32,
}

impl CurvePoint {
    /// A point at whole-pixel coordinates.
    pub const fn from_px(x: i32, y: i32) -> Self {
        Self {
            x: x * SUBPIXELS_PER_PX,
            y: y * SUBPIXELS_PER_PX,
        }
    }
}

/// Height and slope of the curve at the centre of one pixel column.
struct ColumnSample {
    column: i32,
    y: i32,
    slope: i64,
}

/// Walks the pixel columns a curve crosses. `points` must be ordered by x.
struct Columns<'a> {
    points: &'a [CurvePoint],
    segment: usize,
    column: i32,
    last_column: i32,
}

impl<'a> Columns<'a> {
    fn new(points: &'a [CurvePoint]) -> Self {
        let first = points.first().map_or(0, |point| point.x);
        let last = points.last().map_or(-SUBPIXELS_PER_PX, |point| point.x);
        Self {
            points,
            segment: 0,
            column: first.div_euclid(SUBPIXELS_PER_PX),
            last_column: (last - 1).div_euclid(SUBPIXELS_PER_PX),
        }
    }
}

impl Iterator for Columns<'_> {
    type Item = ColumnSample;

    fn next(&mut self) -> Option<ColumnSample> {
        if self.points.len() < 2 || self.column > self.last_column {
            return None;
        }
        let column = self.column;
        let center = column * SUBPIXELS_PER_PX + HALF_PX;
        while self.segment + 2 < self.points.len() && self.points[self.segment + 1].x <= center {
            self.segment += 1;
        }
        let from = self.points[self.segment];
        let to = self.points[self.segment + 1];
        let run = (to.x - from.x).max(1) as i64;
        let rise = (to.y - from.y) as i64;
        let along = (center - from.x).clamp(0, run as i32) as i64;
        self.column += 1;
        Some(ColumnSample {
            column,
            y: from.y + (rise * along / run) as i32,
            slope: (rise * SLOPE_ONE / run).clamp(-MAX_SLOPE, MAX_SLOPE),
        })
    }
}

/// Alpha of pixel row `row` for a span covering `top..bottom` (sub-pixels).
fn row_alpha(row: i32, top: i32, bottom: i32) -> u8 {
    let row_top = row * SUBPIXELS_PER_PX;
    let covered = bottom.min(row_top + SUBPIXELS_PER_PX) - top.max(row_top);
    (covered.clamp(0, SUBPIXELS_PER_PX) * ALPHA_PER_SUB).min(OPAQUE as i32) as u8
}

/// Stroke the curve through `points` (ordered by x) `width_px` wide.
pub fn stroke_curve<C: Canvas>(
    canvas: &mut C,
    points: &[CurvePoint],
    width_px: u32,
    color: Rgb565,
) {
    let _section = render_profile::enter(Section::Chart);
    let half_width = (width_px as i32 * HALF_PX) as i64;
    for sample in Columns::new(points) {
        // A stroke of constant thickness is taller where the curve is steep.
        let stretch = ((SLOPE_ONE * SLOPE_ONE + sample.slope * sample.slope) as u64).isqrt() as i64;
        let half_height = ((half_width * stretch) >> SLOPE_SHIFT) as i32;
        let top = sample.y - half_height;
        let bottom = sample.y + half_height;
        for row in top.div_euclid(SUBPIXELS_PER_PX)..=(bottom - 1).div_euclid(SUBPIXELS_PER_PX) {
            let alpha = row_alpha(row, top, bottom);
            if alpha != 0 {
                canvas.blend_pixel(Point::new(sample.column, row), color, alpha);
            }
        }
    }
}

/// Fill from the curve down to `bottom_y` with `color`, fading from
/// `top_alpha` at `top_y` to transparent at `bottom_y`.
pub fn fill_under_curve<C: Canvas>(
    canvas: &mut C,
    points: &[CurvePoint],
    top_y: i32,
    bottom_y: i32,
    color: Rgb565,
    top_alpha: u8,
) {
    let _section = render_profile::enter(Section::Chart);
    let height = (bottom_y - top_y).max(1);
    for sample in Columns::new(points) {
        let curve_bottom = bottom_y * SUBPIXELS_PER_PX;
        for row in sample.y.div_euclid(SUBPIXELS_PER_PX)..bottom_y {
            let fade = ((bottom_y - row).clamp(0, height) * OPAQUE as i32 / height) as u8;
            let coverage = row_alpha(row, sample.y, curve_bottom);
            let alpha = scale_alpha(scale_alpha(top_alpha, fade), coverage);
            if alpha != 0 {
                canvas.blend_pixel(Point::new(sample.column, row), color, alpha);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display_profile::DisplayProfile;
    use crate::framebuffer::FrameBuffer;

    const PROFILE: DisplayProfile = DisplayProfile::rectangular(100, 100);
    const WHITE: Rgb565 = Rgb565::WHITE;

    fn column_coverage(canvas: &FrameBuffer, x: i32) -> f64 {
        (0..100)
            .map(|y| canvas.pixel(Point::new(x, y)).g() as f64 / 63.0)
            .sum()
    }

    #[test]
    fn flat_line_is_exactly_its_width() {
        let mut canvas = FrameBuffer::new(&PROFILE);
        let points = [CurvePoint::from_px(10, 50), CurvePoint::from_px(90, 50)];
        stroke_curve(&mut canvas, &points, 4, WHITE);
        for x in 10..90 {
            assert!((column_coverage(&canvas, x) - 4.0).abs() < 0.05);
        }
        assert_eq!(column_coverage(&canvas, 9), 0.0);
        assert_eq!(column_coverage(&canvas, 90), 0.0);
        assert_eq!(canvas.pixel(Point::new(50, 48)), WHITE);
        assert_eq!(canvas.pixel(Point::new(50, 51)), WHITE);
        assert_eq!(canvas.pixel(Point::new(50, 47)), Rgb565::BLACK);
    }

    #[test]
    fn half_pixel_offsets_blend_both_edges() {
        let mut canvas = FrameBuffer::new(&PROFILE);
        let y = 50 * SUBPIXELS_PER_PX + HALF_PX;
        let points = [CurvePoint { x: 160, y }, CurvePoint { x: 1440, y }];
        stroke_curve(&mut canvas, &points, 2, WHITE);
        let top = canvas.pixel(Point::new(50, 49));
        let bottom = canvas.pixel(Point::new(50, 51));
        assert_eq!(canvas.pixel(Point::new(50, 50)), WHITE);
        assert_eq!(top, bottom);
        assert!(top != WHITE && top != Rgb565::BLACK);
    }

    #[test]
    fn diagonal_keeps_its_visual_weight() {
        let mut canvas = FrameBuffer::new(&PROFILE);
        let points = [CurvePoint::from_px(10, 10), CurvePoint::from_px(90, 90)];
        stroke_curve(&mut canvas, &points, 4, WHITE);
        // At 45 degrees the vertical extent is width * sqrt(2).
        let expected = 4.0 * core::f64::consts::SQRT_2;
        assert!((column_coverage(&canvas, 50) - expected).abs() < 0.2);
    }

    #[test]
    fn joints_leave_no_gaps() {
        let mut canvas = FrameBuffer::new(&PROFILE);
        let points = [
            CurvePoint::from_px(10, 80),
            CurvePoint::from_px(40, 20),
            CurvePoint::from_px(60, 70),
            CurvePoint::from_px(90, 30),
        ];
        stroke_curve(&mut canvas, &points, 3, WHITE);
        for x in 10..90 {
            assert!(column_coverage(&canvas, x) >= 3.0, "gap at column {x}");
        }
    }

    #[test]
    fn fill_fades_towards_the_bottom_and_stops_there() {
        let mut canvas = FrameBuffer::new(&PROFILE);
        let points = [CurvePoint::from_px(10, 20), CurvePoint::from_px(90, 20)];
        fill_under_curve(&mut canvas, &points, 20, 80, WHITE, 128);
        let near_curve = canvas.pixel(Point::new(50, 21)).g();
        let lower = canvas.pixel(Point::new(50, 60)).g();
        assert!(near_curve > lower);
        assert!(lower > 0);
        assert_eq!(canvas.pixel(Point::new(50, 19)), Rgb565::BLACK);
        assert_eq!(canvas.pixel(Point::new(50, 80)), Rgb565::BLACK);
    }

    #[test]
    fn degenerate_curves_draw_nothing() {
        let mut canvas = FrameBuffer::new(&PROFILE);
        stroke_curve(&mut canvas, &[], 3, WHITE);
        stroke_curve(&mut canvas, &[CurvePoint::from_px(5, 5)], 3, WHITE);
        assert_eq!(column_coverage(&canvas, 5), 0.0);
    }
}
