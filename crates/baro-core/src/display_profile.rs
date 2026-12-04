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
const COMPACT_MAX_CONTENT_WIDTH_PX: u32 = 200;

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
    /// M5Stack CoreS3 SE prototype: 320x240 ILI9342C.
    pub const CORES3: Self = Self::rectangular(320, 240);

    /// Rev A board default: 1.28" 240x240 round GC9A01.
    pub const ROUND_240: Self = Self::round(240);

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
        let profile = DisplayProfile::CORES3;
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

    #[test]
    fn large_round_panel_is_regular() {
        assert_eq!(DisplayProfile::round(360).size_class(), SizeClass::Regular);
    }
}
