//! Description of the physical display the UI is rendered on.
//!
//! Nothing in `baro-core` assumes a particular panel. The board (firmware) or
//! the simulator picks a [`DisplayProfile`] and hands it to the
//! [`DisplayManager`](crate::display_manager::DisplayManager); the framebuffer
//! is allocated from it and every page is laid out inside its
//! [`content_bounds`](DisplayProfile::content_bounds).

use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

/// Side of the largest square inscribed in a circle, as a fraction of the
/// circle's diameter (1/sqrt(2)), expressed in thousandths.
const INSCRIBED_SQUARE_PER_MILLE: u32 = 707;

/// Denominator for [`INSCRIBED_SQUARE_PER_MILLE`].
const PER_MILLE: u32 = 1000;

/// Content area narrower than this is laid out with the compact UI variants.
pub const COMPACT_MAX_CONTENT_WIDTH_PX: u32 = 200;

/// Outline of the visible pixel area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayShape {
    /// Every pixel of the `width x height` rectangle is visible.
    Rectangular,
    /// Only the circle inscribed in the pixel rectangle is visible.
    Round,
}

/// Coarse classification of how much room the UI has to work with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeClass {
    /// Small or round panels: one focus item per screen.
    Compact,
    /// Panels with room for dashboards and side-by-side content.
    Regular,
}

/// Geometry of a display panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayProfile {
    width_px: u16,
    height_px: u16,
    shape: DisplayShape,
}

impl DisplayProfile {
    /// Rev A board default: 1.28" 240x240 round GC9A01.
    pub const ROUND_240: Self = Self::round(240);

    /// Waveshare ESP32-S3-Touch-AMOLED-1.43: 1.43" 466x466 round AMOLED.
    pub const ROUND_466: Self = Self::round(466);

    /// A rectangular panel where every pixel is visible.
    pub const fn rectangular(width_px: u16, height_px: u16) -> Self {
        Self {
            width_px,
            height_px,
            shape: DisplayShape::Rectangular,
        }
    }

    /// A round panel of the given diameter.
    pub const fn round(diameter_px: u16) -> Self {
        Self {
            width_px: diameter_px,
            height_px: diameter_px,
            shape: DisplayShape::Round,
        }
    }

    pub const fn width_px(&self) -> u16 {
        self.width_px
    }

    pub const fn height_px(&self) -> u16 {
        self.height_px
    }

    pub const fn shape(&self) -> DisplayShape {
        self.shape
    }

    pub const fn is_round(&self) -> bool {
        matches!(self.shape, DisplayShape::Round)
    }

    /// Number of pixels in the panel's pixel rectangle.
    pub const fn pixel_count(&self) -> usize {
        self.width_px as usize * self.height_px as usize
    }

    /// Pixel dimensions of the panel.
    pub const fn size(&self) -> Size {
        Size::new(self.width_px as u32, self.height_px as u32)
    }

    /// The full pixel rectangle, including corners a round panel hides.
    pub const fn bounds(&self) -> Rectangle {
        Rectangle::new(Point::zero(), self.size())
    }

    /// Largest centered rectangle in which every pixel is visible.
    ///
    /// For a rectangular panel this is the whole panel. For a round panel it
    /// is the square inscribed in the visible circle, so rectangular layouts
    /// placed inside it are never clipped by the bezel.
    pub const fn content_bounds(&self) -> Rectangle {
        match self.shape {
            DisplayShape::Rectangular => self.bounds(),
            DisplayShape::Round => {
                let diameter = self.diameter_px();
                let side = diameter * INSCRIBED_SQUARE_PER_MILLE / PER_MILLE;
                let inset_x = (self.width_px as u32 - side) / 2;
                let inset_y = (self.height_px as u32 - side) / 2;
                Rectangle::new(
                    Point::new(inset_x as i32, inset_y as i32),
                    Size::new(side, side),
                )
            }
        }
    }

    /// How much room the UI has; pages use this to pick a layout variant.
    pub const fn size_class(&self) -> SizeClass {
        if self.content_bounds().size.width < COMPACT_MAX_CONTENT_WIDTH_PX {
            SizeClass::Compact
        } else {
            SizeClass::Regular
        }
    }

    /// Center of the panel.
    pub const fn center(&self) -> Point {
        Point::new(self.width_px as i32 / 2, self.height_px as i32 / 2)
    }

    /// Diameter of the visible circle of a round panel (the shorter side).
    pub const fn diameter_px(&self) -> u32 {
        if self.width_px < self.height_px {
            self.width_px as u32
        } else {
            self.height_px as u32
        }
    }

    /// Columns visible on every row from `top_y` to `bottom_y` (inclusive),
    /// as `(first_x, end_x)` with `end_x` exclusive.
    ///
    /// On a round panel this is the chord of the row farthest from the
    /// center, so a rectangle spanning it is never clipped by the bezel.
    /// Returns `None` when no column is visible on every row of the band.
    pub fn visible_span(&self, top_y: i32, bottom_y: i32) -> Option<(i32, i32)> {
        let last_row = self.height_px as i32 - 1;
        if top_y > bottom_y || bottom_y < 0 || top_y > last_row {
            return None;
        }
        match self.shape {
            DisplayShape::Rectangular => Some((0, self.width_px as i32)),
            DisplayShape::Round => self.round_span(top_y.max(0), bottom_y.min(last_row)),
        }
    }

    /// Chord shared by every row of a band, in the doubled coordinates
    /// [`Self::is_visible`] uses (pixel centers on the integer grid).
    fn round_span(&self, top_y: i32, bottom_y: i32) -> Option<(i32, i32)> {
        let height = self.height_px as i64;
        let width = self.width_px as i64;
        let diameter = self.diameter_px() as i64;
        let doubled_dy = |y: i32| (2 * y as i64 + 1 - height).abs();
        let dy = doubled_dy(top_y).max(doubled_dy(bottom_y));
        if dy > diameter {
            return None;
        }
        let half_chord = (diameter * diameter - dy * dy).isqrt();
        // |2x + 1 - width| <= half_chord, solved for the first and last x.
        let first_x = (width - half_chord).div_euclid(2);
        let last_x = (width + half_chord - 1).div_euclid(2);
        (first_x <= last_x).then_some((first_x as i32, last_x as i32 + 1))
    }

    /// Widest rectangle `height_px` tall starting at `top_y` that is fully
    /// visible, shrunk by `margin_px` on the left and right.
    ///
    /// Rows of a list placed with this get narrower towards the top and
    /// bottom of a round panel. A band with no visible column yields a
    /// zero-width rectangle at the panel's horizontal center.
    pub fn safe_band(&self, top_y: i32, height_px: u32, margin_px: u32) -> Rectangle {
        let bottom_y = top_y + height_px.max(1) as i32 - 1;
        let Some((first_x, end_x)) = self.visible_span(top_y, bottom_y) else {
            return Rectangle::new(Point::new(self.center().x, top_y), Size::new(0, height_px));
        };
        let margin = margin_px as i32;
        let width = (end_x - first_x - 2 * margin).max(0) as u32;
        Rectangle::new(
            Point::new(first_x + margin, top_y),
            Size::new(width, height_px),
        )
    }

    /// Whether the pixel at `point` is physically visible.
    pub fn is_visible(&self, point: Point) -> bool {
        if !self.bounds().contains(point) {
            return false;
        }
        match self.shape {
            DisplayShape::Rectangular => true,
            DisplayShape::Round => {
                // Compare in doubled coordinates so the pixel centers of an
                // even-diameter panel stay on the integer grid.
                let diameter = self.diameter_px() as i64;
                let dx = 2 * point.x as i64 + 1 - self.width_px as i64;
                let dy = 2 * point.y as i64 + 1 - self.height_px as i64;
                dx * dx + dy * dy <= diameter * diameter
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangular_content_is_whole_panel() {
        let profile = DisplayProfile::rectangular(320, 240);
        assert_eq!(profile.content_bounds(), profile.bounds());
        assert_eq!(profile.size_class(), SizeClass::Regular);
        assert!(profile.is_visible(Point::new(0, 0)));
        assert!(!profile.is_visible(Point::new(320, 0)));
    }

    #[test]
    fn round_content_is_inscribed_square() {
        let profile = DisplayProfile::ROUND_240;
        let content = profile.content_bounds();
        assert_eq!(content.size, Size::new(169, 169));
        assert_eq!(content.top_left, Point::new(35, 35));
        assert_eq!(profile.size_class(), SizeClass::Compact);

        // Every corner of the content area is inside the visible circle.
        let bottom_right = content.bottom_right().expect("content area is not empty");
        for corner in [
            content.top_left,
            Point::new(bottom_right.x, content.top_left.y),
            Point::new(content.top_left.x, bottom_right.y),
            bottom_right,
        ] {
            assert!(profile.is_visible(corner), "{corner:?} is clipped");
        }
    }

    #[test]
    fn round_panel_hides_corners() {
        let profile = DisplayProfile::ROUND_240;
        assert!(!profile.is_visible(Point::new(0, 0)));
        assert!(!profile.is_visible(Point::new(239, 239)));
        assert!(profile.is_visible(Point::new(120, 0)));
        assert!(profile.is_visible(profile.center()));
    }

    /// Every pixel of every band's span is visible, and the columns just
    /// outside it are not (on the band's widest-from-center row).
    fn assert_spans_are_tight(profile: DisplayProfile, band_height: i32) {
        for top in 0..profile.height_px() as i32 {
            let bottom = top + band_height - 1;
            let Some((first, end)) = profile.visible_span(top, bottom) else {
                continue;
            };
            for y in top..=bottom.min(profile.height_px() as i32 - 1) {
                for x in [first, end - 1] {
                    assert!(profile.is_visible(Point::new(x, y)), "({x},{y}) hidden");
                }
            }
            let edge_row = if (2 * top + 1 - profile.height_px() as i32).abs()
                >= (2 * bottom + 1 - profile.height_px() as i32).abs()
            {
                top
            } else {
                bottom.min(profile.height_px() as i32 - 1)
            };
            assert!(!profile.is_visible(Point::new(first - 1, edge_row)));
            assert!(!profile.is_visible(Point::new(end, edge_row)));
        }
    }

    #[test]
    fn round_spans_follow_the_circle() {
        for profile in [DisplayProfile::ROUND_240, DisplayProfile::round(241)] {
            for band_height in [1, 7, 40] {
                assert_spans_are_tight(profile, band_height);
            }
        }
    }

    #[test]
    fn round_span_is_full_width_through_the_center() {
        let profile = DisplayProfile::ROUND_240;
        assert_eq!(profile.visible_span(119, 120), Some((0, 240)));
        assert_eq!(profile.visible_span(-5, -1), None);
    }

    #[test]
    fn rectangular_span_is_whole_row() {
        let profile = DisplayProfile::rectangular(320, 240);
        assert_eq!(profile.visible_span(0, 239), Some((0, 320)));
        assert_eq!(profile.visible_span(240, 250), None);
    }

    #[test]
    fn safe_band_applies_margin_and_narrows_near_the_edge() {
        let profile = DisplayProfile::ROUND_240;
        let middle = profile.safe_band(100, 40, 10);
        let near_top = profile.safe_band(20, 20, 10);
        assert_eq!(middle.top_left.y, 100);
        assert!(near_top.size.width < middle.size.width);
        let bottom_right = near_top.bottom_right().expect("band is not empty");
        assert!(profile.is_visible(near_top.top_left));
        assert!(profile.is_visible(bottom_right));
    }

    #[test]
    fn large_round_panel_is_regular() {
        assert_eq!(DisplayProfile::round(360).size_class(), SizeClass::Regular);
    }
}
