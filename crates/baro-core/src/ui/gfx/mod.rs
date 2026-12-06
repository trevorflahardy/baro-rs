//! Anti-aliased rendering primitives.
//!
//! Everything the UI draws that is not an axis-aligned solid rectangle goes
//! through this module: text from coverage atlases ([`font`]), shapes from
//! signed distances ([`shapes`]) and graph strokes ([`chart`]). All of it
//! blends into a [`Canvas`] with integer arithmetic and no heap.

pub mod blend;
pub mod canvas;
pub mod chart;
pub mod font;
pub mod shapes;
pub mod trig;

pub use blend::{OPAQUE, blend, dim, scale_alpha};
pub use canvas::{Canvas, Clip};
pub use chart::{CurvePoint, SUBPIXELS_PER_PX, fill_under_curve, stroke_curve};
pub use font::{CENTERED, Font, HAlign, LEFT_MIDDLE, RIGHT_MIDDLE, VAlign, fit_font};
pub use shapes::{Arc, fill_circle, fill_rounded_rect, stroke_arc, stroke_line};
