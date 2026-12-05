//! Quality status icon: a dot when a reading is fine, a warning triangle when
//! it needs attention.
//!
//! Drawn from primitives because the bitmap fonts have no such glyphs (the
//! Unicode symbols used to render as "?").

use crate::ui::gfx::Canvas;
use embedded_graphics::Drawable as EgDrawable;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, PrimitiveStyle, Triangle};

use crate::metrics::QualityLevel;

/// Width and height of the icon.
pub(super) const STATUS_ICON_SIZE_PX: u32 = 7;

/// Gap between the icon and text beside it.
pub(super) const STATUS_ICON_GAP_PX: i32 = 4;

/// Whether `quality` is bad enough to call for attention.
pub(super) fn needs_attention(quality: QualityLevel) -> bool {
    matches!(quality, QualityLevel::Poor | QualityLevel::Bad)
}

/// Draw the icon for `quality`, centred on `center`, in its quality colour.
pub(super) fn draw_status_icon<D: Canvas>(
    display: &mut D,
    quality: QualityLevel,
    center: Point,
) -> Result<(), D::Error> {
    let style = PrimitiveStyle::with_fill(quality.foreground_color());
    if needs_attention(quality) {
        let half = (STATUS_ICON_SIZE_PX / 2) as i32;
        Triangle::new(
            center + Point::new(0, -half),
            center + Point::new(half, half),
            center + Point::new(-half, half),
        )
        .into_styled(style)
        .draw(display)?;
    } else {
        Circle::with_center(center, STATUS_ICON_SIZE_PX)
            .into_styled(style)
            .draw(display)?;
    }
    Ok(())
}
