//! Layout primitives for consistent spacing and dimensions
//!
//! This module provides spacing constants, padding utilities, and layout
//! helpers to maintain visual consistency throughout the UI.

use crate::display_profile::COMPACT_MAX_CONTENT_WIDTH_PX;

// ============================================================================
// Spacing
// ============================================================================

/// Standard spacing scale for consistent layout
///
/// Use these values for margins, padding, gaps, and other layout measurements
/// to maintain a harmonious visual rhythm across the interface.
///
/// # Design Philosophy
///
/// The spacing scale follows a geometric progression to create clear visual
/// hierarchy and prevent awkward "in-between" spacing decisions.
///
/// # Examples
///
/// ```ignore
/// // Use spacing for padding
/// Padding::all(Spacing::default().medium)
///
/// // Or access directly
/// let gap = Spacing::default().large;
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    /// Minimal spacing (2px) - for tight elements or fine adjustments
    pub tiny: u32,

    /// Small spacing (4px) - for compact layouts
    pub small: u32,

    /// Medium spacing (8px) - standard spacing for most elements
    pub medium: u32,

    /// Large spacing (16px) - for major sections or breathing room
    pub large: u32,

    /// Extra large spacing (24px) - for page-level separation
    pub xlarge: u32,
}

impl Default for Spacing {
    fn default() -> Self {
        Self {
            tiny: 2,
            small: 4,
            medium: 8,
            large: 16,
            xlarge: 24,
        }
    }
}

// ============================================================================
// Border Radius
// ============================================================================

/// Border radius options for rounded corners
///
/// Provides a consistent set of corner radius values to maintain visual
/// coherence across different UI elements.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderRadius {
    /// No rounding (0px) - sharp corners
    pub none: u32,

    /// Small rounding (4px) - subtle softening
    pub small: u32,

    /// Medium rounding (8px) - standard rounded corners
    pub medium: u32,

    /// Large rounding (16px) - pronounced curves
    pub large: u32,

    /// Circular (999px) - creates circular or pill-shaped elements
    pub circle: u32,
}

impl Default for BorderRadius {
    fn default() -> Self {
        Self {
            none: 0,
            small: 4,
            medium: 8,
            large: 16,
            circle: 999,
        }
    }
}

// ============================================================================
// Padding
// ============================================================================

/// Padding around an element (top, right, bottom, left)
///
/// Defines internal spacing within UI elements. Padding creates breathing
/// room between content and its container boundaries.
///
/// # Examples
///
/// ```ignore
/// // Equal padding on all sides (8px)
/// let p = Padding::all(8);
///
/// // Different vertical (12px) and horizontal (16px)
/// let p = Padding::symmetric(12, 16);
///
/// // Individual control: top=8, right=16, bottom=8, left=16
/// let p = Padding::new(8, 16, 8, 16);
///
/// // Calculate total space consumed
/// let total_width = p.horizontal();  // left + right
/// let total_height = p.vertical();   // top + bottom
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Padding {
    /// Top padding (pixels)
    pub top: u32,

    /// Right padding (pixels)
    pub right: u32,

    /// Bottom padding (pixels)
    pub bottom: u32,

    /// Left padding (pixels)
    pub left: u32,
}

impl Padding {
    /// Creates equal padding on all sides
    ///
    /// # Arguments
    /// * `value` - Padding value in pixels, applied to all sides
    ///
    /// # Examples
    ///
    /// ```ignore
    /// let p = Padding::all(8);  // 8px on all sides
    /// ```
    pub fn all(value: u32) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    /// Creates symmetric padding (vertical and horizontal)
    ///
    /// # Arguments
    /// * `vertical` - Padding for top and bottom (pixels)
    /// * `horizontal` - Padding for left and right (pixels)
    ///
    /// # Examples
    ///
    /// ```ignore
    /// let p = Padding::symmetric(12, 16);  // 12px top/bottom, 16px left/right
    /// ```
    pub fn symmetric(vertical: u32, horizontal: u32) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }

    /// Creates padding with individual control for each side
    ///
    /// # Arguments
    /// * `top` - Top padding (pixels)
    /// * `right` - Right padding (pixels)
    /// * `bottom` - Bottom padding (pixels)
    /// * `left` - Left padding (pixels)
    ///
    /// # Examples
    ///
    /// ```ignore
    /// let p = Padding::new(8, 16, 8, 16);
    /// ```
    pub fn new(top: u32, right: u32, bottom: u32, left: u32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    /// Returns total horizontal padding (left + right)
    ///
    /// Useful for calculating element widths accounting for padding.
    pub fn horizontal(&self) -> u32 {
        self.left + self.right
    }

    /// Returns total vertical padding (top + bottom)
    ///
    /// Useful for calculating element heights accounting for padding.
    pub fn vertical(&self) -> u32 {
        self.top + self.bottom
    }
}

// ============================================================================
// Font Metrics
// ============================================================================

/// Character width for FONT_6X10 in pixels
pub const FONT_6X10_CHAR_WIDTH_PX: u32 = 6;

/// Character height for FONT_6X10 in pixels
pub const FONT_6X10_CHAR_HEIGHT_PX: u32 = 10;

/// Line height for FONT_6X10 including 2px inter-line spacing
pub const FONT_6X10_LINE_HEIGHT_PX: u32 = 12;

/// Character height for FONT_10X20 in pixels
pub const FONT_10X20_CHAR_HEIGHT_PX: u32 = 20;

// ============================================================================
// Adaptive Layout
// ============================================================================

/// Pages narrower than this use their compact arrangement: tighter paddings,
/// short labels, stacked rows. The same width at which a
/// [`DisplayProfile`](crate::display_profile::DisplayProfile) becomes compact.
pub const COMPACT_LAYOUT_MAX_WIDTH_PX: u32 = COMPACT_MAX_CONTENT_WIDTH_PX;

/// Whether a page `width_px` wide should use its compact arrangement.
pub const fn is_compact_width(width_px: u32) -> bool {
    width_px < COMPACT_LAYOUT_MAX_WIDTH_PX
}

/// `percent` of `total_px`, but never more than `max_px`.
///
/// Used for bars (headers, footers) that keep their designed height on
/// regular panels and shrink with the page on small ones.
pub const fn proportional_height(total_px: u32, percent: u32, max_px: u32) -> u32 {
    let share = total_px * percent / 100;
    if share < max_px { share } else { max_px }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_width_threshold() {
        assert!(is_compact_width(169));
        assert!(!is_compact_width(COMPACT_LAYOUT_MAX_WIDTH_PX));
        assert!(!is_compact_width(320));
    }

    #[test]
    fn proportional_height_is_capped() {
        assert_eq!(proportional_height(240, 17, 40), 40);
        assert_eq!(proportional_height(169, 17, 40), 28);
        assert_eq!(proportional_height(320, 17, 40), 40);
    }
}
