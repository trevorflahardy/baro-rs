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
use crate::diagnostics::render_profile::{self, Section};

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
#[inline(always)]
fn edge_alpha(inside: i32) -> u8 {
    ((inside + HALF).clamp(0, SUB) * ALPHA_PER_SUB).min(OPAQUE as i32) as u8
}

/// Offsets below this, in sub-pixels, have squares whose sum fits 32 bits.
/// Every offset on a panel up to 2,000 px across is; the 64-bit square root
/// is an order of magnitude slower on the ESP32-S3.
const NARROW_OFFSET_LIMIT: u32 = 1 << 15;

/// Squared length of `(dx, dy)` when both are below
/// [`NARROW_OFFSET_LIMIT`].
#[inline(always)]
fn narrow_squared(dx: i32, dy: i32) -> Option<u32> {
    let (dx, dy) = (dx.unsigned_abs(), dy.unsigned_abs());
    (dx < NARROW_OFFSET_LIMIT && dy < NARROW_OFFSET_LIMIT).then(|| dx * dx + dy * dy)
}

#[inline(always)]
fn distance(dx: i32, dy: i32) -> i32 {
    match narrow_squared(dx, dy) {
        Some(squared) => squared.isqrt() as i32,
        None => ((dx as i64 * dx as i64 + dy as i64 * dy as i64) as u64).isqrt() as i32,
    }
}

/// Square root of a non-negative `value`, rounded down; 32-bit whenever the
/// value fits.
#[inline(always)]
fn sqrt_floor(value: i64) -> i32 {
    match u32::try_from(value) {
        Ok(narrow) => narrow.isqrt() as i32,
        Err(_) => (value.max(0) as u64).isqrt() as i32,
    }
}

/// How far inside an edge a pixel's centre has to be, in sub-pixels, for the
/// pixel to be fully covered ([`edge_alpha`] gives [`OPAQUE`]).
const SOLID_INSET: i32 = SUB - HALF;

/// Square of `length` sub-pixels; zero for a negative length.
fn squared(length: i32) -> i64 {
    let length = i64::from(length.max(0));
    length * length
}

/// The columns of the row `dy` sub-pixels from the centre of a disc of
/// radius `radius` sub-pixels, centred on column position `cx`, that the
/// disc covers fully: `first..end`, empty when the row has none.
///
/// A pixel is fully covered when its centre is at least [`SOLID_INSET`]
/// inside the edge. Distances are rounded down, so that is every pixel whose
/// squared distance is below `(radius - SOLID_INSET + 1)` squared.
fn solid_columns(cx: i32, radius: i32, dy: i32) -> core::ops::Range<i32> {
    let reach = squared(radius - SOLID_INSET + 1) - squared(dy.abs());
    if reach <= 0 {
        return 0..0;
    }
    // Largest offset whose square is still below `reach`.
    let offset = sqrt_floor(reach - 1);
    let first = (cx - HALF - offset + SUB - 1).div_euclid(SUB);
    let last = (cx - HALF + offset).div_euclid(SUB);
    first..last + 1
}

/// Half-width, in whole pixels, of the row `dy` sub-pixels from the centre of
/// a disc of radius `radius` sub-pixels; `None` when the row misses it.
#[inline(always)]
fn half_chord_px(radius: i32, dy: i32) -> Option<i32> {
    let reach = radius + HALF;
    if dy.abs() > reach {
        return None;
    }
    let squared = reach as i64 * reach as i64 - dy as i64 * dy as i64;
    Some(sqrt_floor(squared) / SUB + 1)
}

/// Half-width, in whole pixels, of the part of a row that lies strictly
/// inside a ring's hole, so those columns can be skipped without a square
/// root. Zero when the row does not cross the hole.
#[inline(always)]
fn hole_half_px(inner_radius: i32, dy: i32) -> i32 {
    let reach = inner_radius - SUB;
    if reach <= 0 || dy.abs() >= reach {
        return 0;
    }
    let squared = reach as i64 * reach as i64 - dy as i64 * dy as i64;
    sqrt_floor(squared) / SUB
}

#[inline(always)]
fn put<C: Canvas>(canvas: &mut C, x: i32, y: i32, color: Rgb565, alpha: u8) {
    if alpha != 0 {
        canvas.blend_pixel(Point::new(x, y), color, alpha);
    }
}

/// A filled disc.
pub fn fill_circle<C: Canvas>(canvas: &mut C, center: Point, radius_px: u32, color: Rgb565) {
    let _section = render_profile::enter(Section::Disc);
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
    let rim = DiscEdge::new(radius);
    for y in first_row..=last_row {
        let dy = pixel_center(y) - cy;
        let Some(half) = half_chord_px(radius, dy) else {
            continue;
        };
        let (first, end) = (center_column - half, center_column + half + 1);
        // The inside of the disc is one fill; only the rim needs a distance
        // per pixel.
        let solid = solid_columns(cx, radius, dy);
        let solid = solid.start.clamp(first, end)..solid.end.clamp(first, end);
        canvas.fill_row(solid.start, solid.end, y, color);
        for x in (first..solid.start).chain(solid.end..end) {
            let dx = pixel_center(x) - cx;
            put(canvas, x, y, color, rim.alpha(dx, dy));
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
#[inline(always)]
fn clockwise_of(direction: (i32, i32), dx: i32, dy: i32) -> bool {
    // A direction is at most `TRIG_ONE` long, so with narrow offsets the
    // products fit 32 bits.
    if dx.unsigned_abs() < NARROW_OFFSET_LIMIT && dy.unsigned_abs() < NARROW_OFFSET_LIMIT {
        direction.0 * dy - direction.1 * dx >= 0
    } else {
        direction.0 as i64 * dy as i64 - direction.1 as i64 * dx as i64 >= 0
    }
}

/// A squared distance as a threshold for 32-bit squared distances; one too
/// large for 32 bits becomes the largest, which no narrow offset reaches.
fn narrow_threshold(squared: i64) -> u32 {
    u32::try_from(squared).unwrap_or(u32::MAX)
}

/// Coverage steps across an anti-aliased edge: one per sub-pixel.
const EDGE_STEPS: usize = SUB as usize;

/// Alpha of a pixel that is `steps` of [`EDGE_STEPS`] inside an edge.
#[inline(always)]
fn step_alpha(steps: usize) -> u8 {
    (steps as i32 * ALPHA_PER_SUB).min(OPAQUE as i32) as u8
}

/// The edge of a disc as squared distances, so a pixel's coverage is a
/// search of a small table instead of a square root.
///
/// [`edge_alpha`] of `radius - distance` has reached step `j` when the
/// distance, rounded down, is at most `radius + HALF - j`: when the squared
/// distance is below `radius + HALF - j + 1` squared.
struct DiscEdge {
    radius: i32,
    /// Squared distance below which step 1, 2, ... is reached; descending.
    below: [u32; EDGE_STEPS],
}

impl DiscEdge {
    /// The edge of a disc of `radius` sub-pixels.
    fn new(radius: i32) -> Self {
        let mut below = [0; EDGE_STEPS];
        for (step, limit) in (1..).zip(below.iter_mut()) {
            *limit = narrow_threshold(squared(radius + HALF + 1 - step));
        }
        Self { radius, below }
    }

    /// Alpha of a pixel at a 32-bit squared distance from the centre.
    #[inline(always)]
    fn alpha_at(&self, squared: u32) -> u8 {
        step_alpha(self.below.partition_point(|limit| squared < *limit))
    }

    /// Alpha of the pixel whose centre is `(dx, dy)` from the disc's centre.
    #[inline(always)]
    fn alpha(&self, dx: i32, dy: i32) -> u8 {
        match narrow_squared(dx, dy) {
            Some(squared) => self.alpha_at(squared),
            None => edge_alpha(self.radius - distance(dx, dy)),
        }
    }
}

/// A ring's coverage of a pixel, from the squared distance to its centre.
struct Ring {
    outer: DiscEdge,
    inner: i32,
    /// Squared distance from which step 1, 2, ... of the hole's edge is
    /// reached; ascending. `distance - inner` has reached step `j` when the
    /// distance is at least `inner - HALF + j`.
    hole_from: [u32; EDGE_STEPS],
    /// Squared distances `solid_from..solid_below` are fully covered.
    solid_from: u32,
    solid_below: u32,
}

impl Ring {
    /// A ring between `inner` and `outer` sub-pixels from its centre.
    fn new(outer: i32, inner: i32) -> Self {
        let mut hole_from = [0; EDGE_STEPS];
        for (step, limit) in (1..).zip(hole_from.iter_mut()) {
            *limit = narrow_threshold(squared(inner - HALF + step));
        }
        Self {
            outer: DiscEdge::new(outer),
            inner,
            hole_from,
            solid_from: narrow_threshold(squared(inner + SOLID_INSET)),
            solid_below: narrow_threshold(squared(outer - SOLID_INSET + 1)),
        }
    }

    /// The columns of the row `dy` sub-pixels from a centre at `cx` that the
    /// ring covers fully: one stretch either side of the hole, left first, or
    /// one across the row where it misses the hole. None on a ring too large
    /// for 32-bit squared distances.
    fn solid_columns(&self, cx: i32, dy: i32) -> [Option<(i32, i32)>; 2] {
        let narrow = self.outer.radius.unsigned_abs() < NARROW_OFFSET_LIMIT - SUB as u32
            && dy.unsigned_abs() < NARROW_OFFSET_LIMIT;
        let row = dy.unsigned_abs() * dy.unsigned_abs();
        if !narrow || row >= self.solid_below {
            return [None, None];
        }
        // Offsets `nearest..=farthest` from the centre column are solid.
        let farthest = (self.solid_below - 1 - row).isqrt() as i32;
        let hole = self.solid_from.saturating_sub(row);
        let nearest = (hole.isqrt() + u32::from(hole.isqrt().pow(2) < hole)) as i32;
        if nearest > farthest {
            return [None, None];
        }
        let column_from = |offset: i32| (cx - HALF + offset + SUB - 1).div_euclid(SUB);
        let column_to = |offset: i32| (cx - HALF + offset).div_euclid(SUB);
        if nearest == 0 {
            return [Some((column_from(-farthest), column_to(farthest))), None];
        }
        [
            Some((column_from(-farthest), column_to(-nearest))),
            Some((column_from(nearest), column_to(farthest))),
        ]
    }

    /// Alpha of the pixel whose centre is `(dx, dy)` from the ring's centre.
    #[inline(always)]
    fn alpha(&self, dx: i32, dy: i32) -> u8 {
        let Some(squared) = narrow_squared(dx, dy) else {
            let from_center = distance(dx, dy);
            return edge_alpha(self.outer.radius - from_center)
                .min(edge_alpha(from_center - self.inner));
        };
        if squared >= self.solid_from && squared < self.solid_below {
            return OPAQUE;
        }
        let outside_hole = self.hole_from.partition_point(|limit| squared >= *limit);
        self.outer.alpha_at(squared).min(step_alpha(outside_hole))
    }
}

/// An arc ready to be asked how much of a pixel it covers.
struct ArcCoverage {
    /// Centre of the ring, in sub-pixels.
    center: (i32, i32),
    ring: Ring,
    cap: DiscEdge,
    start: ArcEnd,
    stop: ArcEnd,
    /// The sweep is a full turn: every pixel of the ring is in it.
    closed: bool,
    /// The sweep is more than half a turn.
    wide: bool,
}

impl ArcCoverage {
    /// The coverage of `arc`; none for an arc with nothing to draw.
    fn of(arc: &Arc) -> Option<Self> {
        if arc.sweep_decidegrees <= 0 || arc.thickness_px == 0 {
            return None;
        }
        let outer = arc.outer_radius_px as i32 * SUB;
        let inner = (outer - arc.thickness_px as i32 * SUB).max(0);
        let mid_radius = (outer + inner) / 2;
        Some(Self {
            center: (arc.center.x * SUB, arc.center.y * SUB),
            ring: Ring::new(outer, inner),
            cap: DiscEdge::new((outer - inner) / 2),
            closed: arc.sweep_decidegrees >= FULL_TURN_DECIDEGREES,
            wide: arc.sweep_decidegrees > HALF_TURN_DECIDEGREES,
            start: arc.end(arc.start_decidegrees, mid_radius),
            stop: arc.end(arc.start_decidegrees + arc.sweep_decidegrees, mid_radius),
        })
    }

    /// Alpha of pixel `(x, y)`.
    #[inline(always)]
    fn alpha(&self, x: i32, y: i32) -> u8 {
        let (px, py) = (pixel_center(x), pixel_center(y));
        let (dx, dy) = (px - self.center.0, py - self.center.1);
        let ring = self.ring.alpha(dx, dy);
        if ring == 0 || self.closed {
            return ring;
        }
        if self.within_sweep(dx, dy) {
            return ring;
        }
        let at_start = self.cap.alpha(px - self.start.cap.0, py - self.start.cap.1);
        let at_stop = self.cap.alpha(px - self.stop.cap.0, py - self.stop.cap.1);
        at_start.max(at_stop).min(ring)
    }

    /// Whether the pixel `(dx, dy)` from the centre lies within the sweep.
    #[inline(always)]
    fn within_sweep(&self, dx: i32, dy: i32) -> bool {
        let after_start = clockwise_of(self.start.direction, dx, dy);
        let before_stop = !clockwise_of(self.stop.direction, dx, dy);
        if self.wide {
            after_start || before_stop
        } else {
            after_start && before_stop
        }
    }

    /// Draw the pixels `columns` of row `y`. The stretches the ring covers
    /// fully are found per row and filled whole where the sweep has them;
    /// only the pixels on an edge are worked out one by one.
    fn draw_span<C: Canvas>(
        &self,
        canvas: &mut C,
        columns: core::ops::RangeInclusive<i32>,
        y: i32,
        color: Rgb565,
    ) {
        let (first, last) = columns.into_inner();
        let dy = pixel_center(y) - self.center.1;
        let mut next = first;
        let solid = self.ring.solid_columns(self.center.0, dy);
        for (from, to) in solid.into_iter().flatten() {
            let (from, to) = (from.max(next), to.min(last));
            if from > to {
                continue;
            }
            self.draw_edge(canvas, next..from, y, color);
            self.draw_solid(canvas, (from, to), (y, dy), color);
            next = to + 1;
        }
        self.draw_edge(canvas, next..last + 1, y, color);
    }

    /// Draw `columns` of row `y` pixel by pixel.
    fn draw_edge<C: Canvas>(
        &self,
        canvas: &mut C,
        columns: core::ops::Range<i32>,
        y: i32,
        color: Rgb565,
    ) {
        let _section = render_profile::enter(Section::ArcEdgePixels);
        for x in columns {
            put(canvas, x, y, color, self.alpha(x, y));
        }
    }

    /// Draw the columns `from..=to` of a row, all of which the ring covers
    /// fully. Each end of the sweep cuts a row at one column at most, so the
    /// run falls into at most three pieces that are each wholly inside or
    /// wholly outside the sweep.
    fn draw_solid<C: Canvas>(
        &self,
        canvas: &mut C,
        (from, to): (i32, i32),
        (y, dy): (i32, i32),
        color: Rgb565,
    ) {
        let _section = render_profile::enter(Section::ArcSolidRuns);
        if self.closed {
            canvas.fill_row(from, to + 1, y, color);
            return;
        }
        let dx = |x: i32| pixel_center(x) - self.center.0;
        let start_cut = change_column(from, to, |x| clockwise_of(self.start.direction, dx(x), dy));
        let stop_cut = change_column(from, to, |x| clockwise_of(self.stop.direction, dx(x), dy));
        let cuts = [
            from,
            start_cut.min(stop_cut),
            start_cut.max(stop_cut),
            to + 1,
        ];
        for piece in cuts.windows(2) {
            let (piece_from, piece_end) = (piece[0], piece[1]);
            if piece_from >= piece_end {
                continue;
            }
            if self.within_sweep(dx(piece_from), dy) {
                canvas.fill_row(piece_from, piece_end, y, color);
            } else {
                self.draw_caps(canvas, piece_from..piece_end, y, color);
            }
        }
    }

    /// Draw `columns` of row `y`, which lie on the ring but outside the
    /// sweep: only a round cap can cover them, and only within its reach.
    fn draw_caps<C: Canvas>(
        &self,
        canvas: &mut C,
        columns: core::ops::Range<i32>,
        y: i32,
        color: Rgb565,
    ) {
        let _section = render_profile::enter(Section::ArcCaps);
        let py = pixel_center(y);
        let mut reaches = [self.start.cap, self.stop.cap].map(|cap| {
            let reach = self.cap.radius + SUB;
            if (py - cap.1).abs() > reach {
                return 0..0;
            }
            let from = (cap.0 - reach - HALF).div_euclid(SUB).max(columns.start);
            let end = ((cap.0 + reach - HALF).div_euclid(SUB) + 1).min(columns.end);
            from..end
        });
        reaches.sort_unstable_by_key(|reach| reach.start);
        let mut next = columns.start;
        for reach in reaches {
            for x in reach.start.max(next)..reach.end {
                let px = pixel_center(x);
                let at_start = self.cap.alpha(px - self.start.cap.0, py - self.start.cap.1);
                let at_stop = self.cap.alpha(px - self.stop.cap.0, py - self.stop.cap.1);
                put(canvas, x, y, color, at_start.max(at_stop));
            }
            next = next.max(reach.end);
        }
    }
}

/// The first column after `from`, up to `to`, where `test` gives another
/// answer than at `from`; `to + 1` when it gives the same answer at `to`.
/// `test` must change its answer at most once between the two.
fn change_column(from: i32, to: i32, test: impl Fn(i32) -> bool) -> i32 {
    let at_from = test(from);
    if test(to) == at_from {
        return to + 1;
    }
    let (mut same, mut changed) = (from, to);
    while changed - same > 1 {
        let middle = same + (changed - same) / 2;
        if test(middle) == at_from {
            same = middle;
        } else {
            changed = middle;
        }
    }
    changed
}

/// Stroke `arc` with round caps.
pub fn stroke_arc<C: Canvas>(canvas: &mut C, arc: &Arc, color: Rgb565) {
    let _section = render_profile::enter(Section::Arc);
    let Some(coverage) = ArcCoverage::of(arc) else {
        return;
    };
    let (cx, cy) = coverage.center;
    let (outer, inner) = (coverage.ring.outer.radius, coverage.ring.inner);

    let radius_px = arc.outer_radius_px as i32;
    for y in arc.center.y - radius_px - 1..=arc.center.y + radius_px {
        let dy = pixel_center(y) - cy;
        let Some(half) = half_chord_px(outer, dy) else {
            continue;
        };
        let (first, last) = (arc.center.x - half - 1, arc.center.x + half);
        // Pixels whose centres are nearer the centre column than this lie in
        // the hole; the row is drawn as the two stretches either side.
        let hole_reach = (hole_half_px(inner, dy) - 1) * SUB;
        let left_last = (cx - HALF - hole_reach).div_euclid(SUB);
        let right_first = (cx - HALF + hole_reach + SUB - 1).div_euclid(SUB);
        if right_first <= left_last + 1 {
            coverage.draw_span(canvas, first..=last, y, color);
        } else {
            coverage.draw_span(canvas, first..=left_last.min(last), y, color);
            coverage.draw_span(canvas, right_first.max(first)..=last, y, color);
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
    let _section = render_profile::enter(Section::RoundedRect);
    let width = rect.size.width as i32;
    let height = rect.size.height as i32;
    if width <= 0 || height <= 0 {
        return;
    }
    let radius = (radius_px as i32).min(width / 2).min(height / 2);
    let left = rect.top_left.x;
    let top = rect.top_left.y;
    let right = left + width;
    let rim = DiscEdge::new(radius * SUB);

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
        // The corner covers its columns fully from some column on; from
        // there to the mirrored column on the right is one fill, and only
        // the rim before it needs a distance per pixel.
        let corner_x = (left + radius) * SUB;
        let dy = pixel_center(y) - corner_y * SUB;
        let solid = solid_columns(corner_x, radius * SUB, dy);
        let solid_from = if solid.end >= left + radius {
            solid.start.clamp(left, left + radius)
        } else {
            left + radius
        };
        canvas.fill_row(solid_from, right - (solid_from - left), y, color);
        for x in left..solid_from {
            let dx = pixel_center(x) - corner_x;
            let alpha = rim.alpha(dx, dy);
            put(canvas, x, y, color, alpha);
            put(canvas, right - 1 - (x - left), y, color, alpha);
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
    let _section = render_profile::enter(Section::Line);
    let half_width = width_px as i32 * HALF;
    let (ax, ay) = (from.x * SUB, from.y * SUB);
    let (bx, by) = (to.x * SUB, to.y * SUB);
    let (abx, aby) = ((bx - ax) as i64, (by - ay) as i64);
    let length_squared = abx * abx + aby * aby;
    let margin = width_px as i32 / 2 + 1;
    let stroke = DiscEdge::new(half_width);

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
            let alpha = stroke.alpha(px - nearest_x, py - nearest_y);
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

    /// Drawing an arc in runs must give the pixels that working every pixel
    /// out on its own gives.
    #[test]
    fn an_arc_drawn_in_runs_matches_one_drawn_pixel_by_pixel() {
        for (radius, thickness) in [(40, 1), (40, 6), (30, 14), (22, 22), (8, 3)] {
            for start in (0..FULL_TURN_DECIDEGREES).step_by(370) {
                for sweep in [1, 150, 900, 1799, 1800, 1801, 2700, 3599, 3600] {
                    let arc = Arc {
                        center: Point::new(49, 51),
                        outer_radius_px: radius,
                        thickness_px: thickness,
                        start_decidegrees: start,
                        sweep_decidegrees: sweep,
                    };
                    let mut in_runs = canvas();
                    stroke_arc(&mut in_runs, &arc, WHITE);

                    let mut by_pixel = canvas();
                    let coverage = ArcCoverage::of(&arc).expect("the arc has pixels");
                    for y in 0..SIDE {
                        for x in 0..SIDE {
                            put(&mut by_pixel, x, y, WHITE, coverage.alpha(x, y));
                        }
                    }

                    for y in 0..SIDE {
                        for x in 0..SIDE {
                            let point = Point::new(x, y);
                            assert_eq!(
                                in_runs.pixel(point),
                                by_pixel.pixel(point),
                                "radius {radius} thickness {thickness} start {start} sweep {sweep} at {point:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_column_where_an_answer_changes_is_found() {
        assert_eq!(change_column(3, 20, |x| x < 11), 11);
        assert_eq!(change_column(3, 20, |x| x >= 4), 4);
        assert_eq!(change_column(3, 20, |x| x < 20), 20);
        assert_eq!(change_column(3, 20, |_| true), 21);
        assert_eq!(change_column(7, 7, |_| false), 8);
    }
}
