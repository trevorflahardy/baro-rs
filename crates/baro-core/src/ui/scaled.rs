//! Integer up-scaling for bitmap fonts.
//!
//! The mono fonts shipped with `embedded-graphics` top out at 10x20 px. Rather
//! than embed larger font tables, [`ScaledTarget`] wraps any draw target and
//! replays every pixel as a `scale x scale` block, which lets a page size its
//! hero text to whatever panel it is running on.

use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use embedded_graphics::text::{Baseline, Text};

/// Draw target adapter that magnifies everything drawn through it.
///
/// Coordinates passed to the adapter are in unscaled units relative to
/// `origin`; each pixel lands on the wrapped target as a filled square.
pub struct ScaledTarget<'a, D> {
    target: &'a mut D,
    origin: Point,
    scale: u32,
}

impl<'a, D> ScaledTarget<'a, D> {
    /// Wrap `target`, placing unscaled `(0, 0)` at `origin`.
    ///
    /// A `scale` of zero is treated as one so drawing never silently vanishes.
    pub fn new(target: &'a mut D, origin: Point, scale: u32) -> Self {
        Self {
            target,
            origin,
            scale: scale.max(1),
        }
    }
}

impl<D: DrawTarget> Dimensions for ScaledTarget<'_, D> {
    fn bounding_box(&self) -> Rectangle {
        let outer = self.target.bounding_box();
        Rectangle::new(
            Point::zero(),
            Size::new(
                outer.size.width / self.scale,
                outer.size.height / self.scale,
            ),
        )
    }
}

impl<D: DrawTarget> DrawTarget for ScaledTarget<'_, D> {
    type Color = D::Color;
    type Error = D::Error;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        let scale = self.scale as i32;
        let block = Size::new(self.scale, self.scale);
        for Pixel(point, color) in pixels {
            let top_left = self.origin + Point::new(point.x * scale, point.y * scale);
            self.target
                .fill_solid(&Rectangle::new(top_left, block), color)?;
        }
        Ok(())
    }
}

/// Pixel size of `text` rendered in `font` at the given integer `scale`.
pub fn scaled_text_size(text: &str, font: &MonoFont<'_>, scale: u32) -> Size {
    let glyphs = text.chars().count() as u32;
    let advance = font.character_size.width + font.character_spacing;
    let width = (glyphs * advance).saturating_sub(font.character_spacing);
    Size::new(width * scale, font.character_size.height * scale)
}

/// Largest scale in `1..=max_scale` at which `text` fits in `max_width_px`.
pub fn fit_text_scale(text: &str, font: &MonoFont<'_>, max_width_px: u32, max_scale: u32) -> u32 {
    (1..=max_scale.max(1))
        .rev()
        .find(|&scale| scaled_text_size(text, font, scale).width <= max_width_px)
        .unwrap_or(1)
}

/// Draw `text` magnified by `scale`, centered on `center`.
pub fn draw_scaled_text_centered<D>(
    display: &mut D,
    text: &str,
    center: Point,
    font: &MonoFont<'_>,
    scale: u32,
    color: Rgb565,
) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb565>,
{
    let size = scaled_text_size(text, font, scale);
    let origin = center - Point::new(size.width as i32 / 2, size.height as i32 / 2);
    let mut scaled = ScaledTarget::new(display, origin, scale);
    Text::with_baseline(
        text,
        Point::zero(),
        MonoTextStyle::new(font, color),
        Baseline::Top,
    )
    .draw(&mut scaled)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_graphics::mono_font::iso_8859_1::FONT_10X20;

    #[test]
    fn text_size_scales_linearly() {
        assert_eq!(scaled_text_size("23.4", &FONT_10X20, 1), Size::new(40, 20));
        assert_eq!(scaled_text_size("23.4", &FONT_10X20, 3), Size::new(120, 60));
    }

    #[test]
    fn fit_picks_largest_scale_that_fits() {
        assert_eq!(fit_text_scale("23.4", &FONT_10X20, 144, 4), 3);
        assert_eq!(fit_text_scale("1013.2", &FONT_10X20, 144, 4), 2);
        // Never returns zero, even when nothing fits.
        assert_eq!(fit_text_scale("1013.2", &FONT_10X20, 10, 4), 1);
    }
}
