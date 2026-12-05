//! Anti-aliased shapes: discs, rings, arcs, rounded rectangles and lines.
//!
//! Every shape is rendered from its signed distance to the pixel centre, in
//! integer sixteenths of a pixel. A pixel fully inside is set, a pixel on the
//! edge is blended by how much of it the shape covers. Square roots are
//! integer and only taken for pixels near the shape.
//!
//! Coordinates name pixel corners: a disc centred on `(10, 10)` with radius 4
//! covers the pixels 6..14 on both axes.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use super::blend::OPAQUE;
use super::canvas::Canvas;
use super::trig::{FULL_TURN_DECIDEGREES, TRIG_SHIFT, sin_cos};

/// Sub-pixel units per pixel.
const SUB: i32 = 16;
/// Offset from a pixel's corner to its centre.
const HALF: i32 = SUB / 2;
/// Alpha contributed by one sub-pixel unit of coverage.
const ALPHA_PER_SUB: i32 = (OPAQUE as i32 + 1) / SUB;
const HALF_TURN_DECIDEGREES: i32 = FULL_TURN_DECIDEGREES / 2;
/// Fractional bits of the position along a line segment.
const SEGMENT_SHIFT: u32 = 10;
const SEGMENT_ONE: i64 = 1 << SEGMENT_SHIFT;

/// Sub-pixel coordinate of the centre of pixel `index`.
const fn pixel_center(index: i32) -> i32 {
    index * SUB + HALF
}

/// Alpha for a pixel whose centre is `inside` sub-pixel units inside an edge
/// (negative when outside).
fn edge_alpha(inside: i32) -> u8 {
    ((inside + HALF).clamp(0, SUB) * ALPHA_PER_SUB).min(OPAQUE as i32) as u8
}

fn distance(dx: i32, dy: i32) -> i32 {
    ((dx as i64 * dx as i64 + dy as i64 * dy as i64) as u64).isqrt() as i32
}

/// Half-width, in whole pixels, of the row `dy` sub-pixels from the centre of
/// a disc of radius `radius` sub-pixels; `None` when the row misses it.
fn half_chord_px(radius: i32, dy: i32) -> Option<i32> {
    let reach = radius + HALF;
    if dy.abs() > reach {
        return None;
    }
    let squared = reach as i64 * reach as i64 - dy as i64 * dy as i64;
    Some((squared as u64).isqrt() as i32 / SUB + 1)
}

/// Half-width, in whole pixels, of the part of a row that lies strictly
/// inside a ring's hole, so those columns can be skipped without a square
/// root. Zero when the row does not cross the hole.
fn hole_half_px(inner_radius: i32, dy: i32) -> i32 {
    let reach = inner_radius - SUB;
    if reach <= 0 || dy.abs() >= reach {
        return 0;
    }
    let squared = reach as i64 * reach as i64 - dy as i64 * dy as i64;
    (squared as u64).isqrt() as i32 / SUB
}

fn put<C: Canvas>(canvas: &mut C, x: i32, y: i32, color: Rgb565, alpha: u8) {
    if alpha != 0 {
        canvas.blend_pixel(Point::new(x, y), color, alpha);
    }
}

/// A filled disc.
pub fn fill_circle<C: Canvas>(canvas: &mut C, center: Point, radius_px: u32, color: Rgb565) {
    fill_disc_sub(
        canvas,
        center.x * SUB,
        center.y * SUB,
        radius_px as i32 * SUB,
        color,
    );
}

fn fill_disc_sub<C: Canvas>(canvas: &mut C, cx: i32, cy: i32, radius: i32, color: Rgb565) {
    let first_row = (cy - radius).div_euclid(SUB) - 1;
    let last_row = (cy + radius).div_euclid(SUB) + 1;
    let center_column = cx.div_euclid(SUB);
    for y in first_row..=last_row {
        let dy = pixel_center(y) - cy;
        let Some(half) = half_chord_px(radius, dy) else {
            continue;
        };
        for x in center_column - half..=center_column + half {
            let dx = pixel_center(x) - cx;
            put(canvas, x, y, color, edge_alpha(radius - distance(dx, dy)));
        }
    }
}

/// Part of a ring: a gauge track or its filled portion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arc {
    pub center: Point,
    /// Radius of the outer edge.
    pub outer_radius_px: u32,
    /// Radial width of the stroke.
    pub thickness_px: u32,
    /// Where the arc begins, in tenths of a degree clockwise from 3 o'clock.
    pub start_decidegrees: i32,
    /// Angle covered, clockwise, in tenths of a degree. A full turn or more
    /// draws a closed ring.
    pub sweep_decidegrees: i32,
}

/// Unit direction (Q14) and cap centre (sub-pixels) of one end of an arc.
struct ArcEnd {
    direction: (i32, i32),
    cap: (i32, i32),
}

impl Arc {
    fn end(&self, decidegrees: i32, mid_radius: i32) -> ArcEnd {
        let (sin, cos) = sin_cos(decidegrees);
        ArcEnd {
            direction: (cos, sin),
            cap: (
                self.center.x * SUB + ((mid_radius * cos) >> TRIG_SHIFT),
                self.center.y * SUB + ((mid_radius * sin) >> TRIG_SHIFT),
            ),
        }
    }

    /// Point on the centreline of the stroke at `decidegrees`.
    pub fn point_at(&self, decidegrees: i32) -> Point {
        let mid_radius = self.outer_radius_px as i32 * SUB - self.thickness_px as i32 * HALF;
        let end = self.end(decidegrees, mid_radius);
        Point::new((end.cap.0 + HALF) / SUB, (end.cap.1 + HALF) / SUB)
    }
}

/// Positive when `(dx, dy)` lies clockwise of `direction` (within half a turn).
fn clockwise_of(direction: (i32, i32), dx: i32, dy: i32) -> bool {
    direction.0 as i64 * dy as i64 - direction.1 as i64 * dx as i64 >= 0
}

/// Stroke `arc` with round caps.
pub fn stroke_arc<C: Canvas>(canvas: &mut C, arc: &Arc, color: Rgb565) {
    if arc.sweep_decidegrees <= 0 || arc.thickness_px == 0 {
        return;
    }
    let outer = arc.outer_radius_px as i32 * SUB;
    let inner = (outer - arc.thickness_px as i32 * SUB).max(0);
    let cap_radius = (outer - inner) / 2;
    let mid_radius = (outer + inner) / 2;
    let closed = arc.sweep_decidegrees >= FULL_TURN_DECIDEGREES;
    let start = arc.end(arc.start_decidegrees, mid_radius);
    let stop = arc.end(arc.start_decidegrees + arc.sweep_decidegrees, mid_radius);
    let wide = arc.sweep_decidegrees > HALF_TURN_DECIDEGREES;

    let cx = arc.center.x * SUB;
    let cy = arc.center.y * SUB;
    let radius_px = arc.outer_radius_px as i32;
    for y in arc.center.y - radius_px - 1..=arc.center.y + radius_px {
        let dy = pixel_center(y) - cy;
        let Some(half) = half_chord_px(outer, dy) else {
            continue;
        };
        let hole = hole_half_px(inner, dy);
        for x in arc.center.x - half - 1..=arc.center.x + half {
            let dx = pixel_center(x) - cx;
            if dx.abs() < (hole - 1) * SUB {
                continue;
            }
            let from_center = distance(dx, dy);
            let ring = edge_alpha(outer - from_center).min(edge_alpha(from_center - inner));
            if ring == 0 {
                continue;
            }
            let after_start = clockwise_of(start.direction, dx, dy);
            let before_stop = !clockwise_of(stop.direction, dx, dy);
            let within = closed
                || if wide {
                    after_start || before_stop
                } else {
                    after_start && before_stop
                };
            let alpha = if within {
                ring
            } else {
                let to_start =
                    distance(pixel_center(x) - start.cap.0, pixel_center(y) - start.cap.1);
                let to_stop = distance(pixel_center(x) - stop.cap.0, pixel_center(y) - stop.cap.1);
                edge_alpha(cap_radius - to_start.min(to_stop)).min(ring)
            };
            put(canvas, x, y, color, alpha);
        }
    }
}

/// A filled rectangle with rounded corners. A radius of half the height (or
/// more) gives a pill.
pub fn fill_rounded_rect<C: Canvas>(
    canvas: &mut C,
    rect: Rectangle,
    radius_px: u32,
    color: Rgb565,
) {
    let width = rect.size.width as i32;
    let height = rect.size.height as i32;
    if width <= 0 || height <= 0 {
        return;
    }
    let radius = (radius_px as i32).min(width / 2).min(height / 2);
    let left = rect.top_left.x;
    let top = rect.top_left.y;
    let right = left + width;

    for row in 0..height {
        let y = top + row;
        // Rows through the corners are inset; the rest span the full width.
        let corner_row = if row < radius {
            Some(top + radius)
        } else if row >= height - radius {
            Some(top + height - radius)
        } else {
            None
        };
        let Some(corner_y) = corner_row else {
            canvas.fill_row(left, right, y, color);
            continue;
        };
        canvas.fill_row(left + radius, right - radius, y, color);
        let dy = pixel_center(y) - corner_y * SUB;
        for column in 0..radius {
            let dx = pixel_center(left + column) - (left + radius) * SUB;
            let alpha = edge_alpha(radius * SUB - distance(dx, dy));
            put(canvas, left + column, y, color, alpha);
            put(canvas, right - 1 - column, y, color, alpha);
        }
    }
}

/// A straight stroke with round ends, between two pixel corners.
pub fn stroke_line<C: Canvas>(
    canvas: &mut C,
    from: Point,
    to: Point,
    width_px: u32,
    color: Rgb565,
) {
    let half_width = width_px as i32 * HALF;
    let (ax, ay) = (from.x * SUB, from.y * SUB);
    let (bx, by) = (to.x * SUB, to.y * SUB);
    let (abx, aby) = ((bx - ax) as i64, (by - ay) as i64);
    let length_squared = abx * abx + aby * aby;
    let margin = width_px as i32 / 2 + 1;

    for y in from.y.min(to.y) - margin..=from.y.max(to.y) + margin {
        for x in from.x.min(to.x) - margin..=from.x.max(to.x) + margin {
            let (px, py) = (pixel_center(x), pixel_center(y));
            let along = if length_squared == 0 {
                0
            } else {
                let dot = (px - ax) as i64 * abx + (py - ay) as i64 * aby;
                (dot * SEGMENT_ONE / length_squared).clamp(0, SEGMENT_ONE)
            };
            let nearest_x = ax + ((abx * along) >> SEGMENT_SHIFT) as i32;
            let nearest_y = ay + ((aby * along) >> SEGMENT_SHIFT) as i32;
            let alpha = edge_alpha(half_width - distance(px - nearest_x, py - nearest_y));
            put(canvas, x, y, color, alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display_profile::DisplayProfile;
    use crate::framebuffer::FrameBuffer;

    const SIDE: i32 = 100;
    const PROFILE: DisplayProfile = DisplayProfile::rectangular(SIDE as u16, SIDE as u16);
    const WHITE: Rgb565 = Rgb565::WHITE;
    const CENTER: Point = Point::new(50, 50);

    fn canvas() -> FrameBuffer {
        FrameBuffer::new(&PROFILE)
    }

    /// Sum of green-channel coverage, in pixels.
    fn covered_area(canvas: &FrameBuffer) -> f64 {
        let mut total = 0.0;
        for y in 0..SIDE {
            for x in 0..SIDE {
                total += canvas.pixel(Point::new(x, y)).g() as f64 / 63.0;
            }
        }
        total
    }

    fn lit(canvas: &FrameBuffer, x: i32, y: i32) -> bool {
        canvas.pixel(Point::new(x, y)) != Rgb565::BLACK
    }

    #[test]
    fn disc_area_matches_pi_r_squared() {
        let mut canvas = canvas();
        fill_circle(&mut canvas, CENTER, 20, WHITE);
        let expected = core::f64::consts::PI * 400.0;
        assert!((covered_area(&canvas) - expected).abs() < expected * 0.01);
    }

    #[test]
    fn disc_is_solid_inside_soft_at_the_edge_and_empty_outside() {
        let mut canvas = canvas();
        fill_circle(&mut canvas, CENTER, 20, WHITE);
        assert_eq!(canvas.pixel(CENTER), WHITE);
        assert_eq!(canvas.pixel(Point::new(50, 31)), WHITE);
        assert!(!lit(&canvas, 50, 28));
        assert!(!lit(&canvas, 72, 50));
        let partial = (0..SIDE)
            .flat_map(|y| (0..SIDE).map(move |x| Point::new(x, y)))
            .filter(|point| {
                let pixel = canvas.pixel(*point);
                pixel != WHITE && pixel != Rgb565::BLACK
            })
            .count();
        assert!(partial > 40, "the rim must be anti-aliased");
    }

    #[test]
    fn disc_is_symmetric() {
        let mut canvas = canvas();
        fill_circle(&mut canvas, CENTER, 13, WHITE);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let mirrored = Point::new(SIDE - 1 - x, SIDE - 1 - y);
                assert_eq!(canvas.pixel(Point::new(x, y)), canvas.pixel(mirrored));
            }
        }
    }

    #[test]
    fn closed_ring_area_matches_the_annulus() {
        let mut canvas = canvas();
        let ring = Arc {
            center: CENTER,
            outer_radius_px: 40,
            thickness_px: 10,
            start_decidegrees: 0,
            sweep_decidegrees: FULL_TURN_DECIDEGREES,
        };
        stroke_arc(&mut canvas, &ring, WHITE);
        let expected = core::f64::consts::PI * (1600.0 - 900.0);
        assert!((covered_area(&canvas) - expected).abs() < expected * 0.01);
        assert!(!lit(&canvas, 50, 50), "the hole stays empty");
    }

    #[test]
    fn arc_covers_only_its_sweep_plus_caps() {
        let mut canvas = canvas();
        // Quarter turn from 3 o'clock to 6 o'clock.
        let arc = Arc {
            center: CENTER,
            outer_radius_px: 40,
            thickness_px: 8,
            start_decidegrees: 0,
            sweep_decidegrees: 900,
        };
        stroke_arc(&mut canvas, &arc, WHITE);
        assert!(lit(&canvas, 75, 75), "middle of the sweep");
        assert!(lit(&canvas, 86, 51), "start");
        assert!(lit(&canvas, 51, 86), "end");
        assert!(lit(&canvas, 86, 47), "round cap extends past the start");
        assert!(!lit(&canvas, 86, 40), "but not far");
        assert!(!lit(&canvas, 25, 25), "opposite quadrant");
        assert!(!lit(&canvas, 14, 50), "9 o'clock");

        // Quarter annulus plus one full cap disc (half at each end).
        let expected =
            core::f64::consts::PI * (1600.0 - 1024.0) / 4.0 + core::f64::consts::PI * 16.0;
        assert!((covered_area(&canvas) - expected).abs() < expected * 0.03);
    }

    #[test]
    fn wide_arc_leaves_only_its_gap_open() {
        let mut canvas = canvas();
        // The dial gauge: three quarters of a turn, open at the bottom.
        let arc = Arc {
            center: CENTER,
            outer_radius_px: 40,
            thickness_px: 8,
            start_decidegrees: 1350,
            sweep_decidegrees: 2700,
        };
        stroke_arc(&mut canvas, &arc, WHITE);
        assert!(lit(&canvas, 50, 14), "top");
        assert!(lit(&canvas, 14, 50), "left");
        assert!(lit(&canvas, 86, 50), "right");
        assert!(!lit(&canvas, 50, 86), "bottom gap");
    }

    #[test]
    fn empty_arcs_draw_nothing() {
        let mut canvas = canvas();
        let arc = Arc {
            center: CENTER,
            outer_radius_px: 40,
            thickness_px: 8,
            start_decidegrees: 0,
            sweep_decidegrees: 0,
        };
        stroke_arc(&mut canvas, &arc, WHITE);
        assert_eq!(covered_area(&canvas), 0.0);
    }

    #[test]
    fn rounded_rect_area_and_corners() {
        let mut canvas = canvas();
        let rect = Rectangle::new(Point::new(10, 20), Size::new(60, 40));
        fill_rounded_rect(&mut canvas, rect, 10, WHITE);
        let expected = 60.0 * 40.0 - (4.0 - core::f64::consts::PI) * 100.0;
        assert!((covered_area(&canvas) - expected).abs() < expected * 0.01);
        assert!(!lit(&canvas, 10, 20), "corner is cut");
        assert!(lit(&canvas, 40, 20), "top edge is not");
        assert!(lit(&canvas, 10, 40), "left edge is not");
        assert!(!lit(&canvas, 9, 40));
        assert!(!lit(&canvas, 70, 40));
    }

    #[test]
    fn oversized_radius_makes_a_pill() {
        let mut canvas = canvas();
        let rect = Rectangle::new(Point::new(10, 40), Size::new(80, 20));
        fill_rounded_rect(&mut canvas, rect, 100, WHITE);
        let expected = 60.0 * 20.0 + core::f64::consts::PI * 100.0;
        assert!((covered_area(&canvas) - expected).abs() < expected * 0.01);
    }

    #[test]
    fn line_area_is_a_capsule() {
        let mut canvas = canvas();
        stroke_line(
            &mut canvas,
            Point::new(20, 20),
            Point::new(80, 60),
            6,
            WHITE,
        );
        let length = (60.0f64 * 60.0 + 40.0 * 40.0).sqrt();
        let expected = length * 6.0 + core::f64::consts::PI * 9.0;
        assert!((covered_area(&canvas) - expected).abs() < expected * 0.02);
        assert!(lit(&canvas, 50, 40));
        assert!(!lit(&canvas, 50, 30));
    }
}
