//! Drawing surface with read-back, so shapes and text can be anti-aliased.
//!
//! `embedded-graphics` draw targets are write-only. Anti-aliasing has to mix
//! an edge pixel with whatever is already underneath, so pages draw onto a
//! [`Canvas`]: a draw target that can also blend. The framebuffer is the
//! canvas on hardware and in the simulator.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

/// A draw target that can blend a colour over its current contents.
///
/// Blending reads what is already drawn, so a region must be cleared before
/// it is redrawn; otherwise edge pixels darken a little more on every pass.
pub trait Canvas: DrawTarget<Color = Rgb565> {
    /// Blend `color` over the pixel at `point`. Points off the surface are
    /// ignored.
    fn blend_pixel(&mut self, point: Point, color: Rgb565, alpha: u8);

    /// Set the pixels `x_start..x_end` of row `y` to `color`.
    fn fill_row(&mut self, x_start: i32, x_end: i32, y: i32, color: Rgb565) {
        if x_end > x_start {
            let row = Rectangle::new(
                Point::new(x_start, y),
                Size::new((x_end - x_start) as u32, 1),
            );
            // A canvas is a memory surface; filling it cannot fail.
            let _ = self.fill_solid(&row, color);
        }
    }

    /// Blend `color` over the pixels `x_start..x_end` of row `y`.
    fn blend_row(&mut self, x_start: i32, x_end: i32, y: i32, color: Rgb565, alpha: u8) {
        for x in x_start..x_end {
            self.blend_pixel(Point::new(x, y), color, alpha);
        }
    }
}

/// A canvas that only lets drawing through inside `area`: the viewport of a
/// scrolling list.
pub struct Clip<'a, C> {
    inner: &'a mut C,
    area: Rectangle,
}

impl<'a, C: Canvas> Clip<'a, C> {
    pub fn new(inner: &'a mut C, area: Rectangle) -> Self {
        Self { inner, area }
    }
}

impl<C: Canvas> Dimensions for Clip<'_, C> {
    fn bounding_box(&self) -> Rectangle {
        self.area
    }
}

impl<C: Canvas> DrawTarget for Clip<'_, C> {
    type Color = Rgb565;
    type Error = C::Error;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        let area = self.area;
        self.inner
            .draw_iter(pixels.into_iter().filter(|pixel| area.contains(pixel.0)))
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Self::Color) -> Result<(), Self::Error> {
        self.inner.fill_solid(&area.intersection(&self.area), color)
    }
}

impl<C: Canvas> Canvas for Clip<'_, C> {
    fn blend_pixel(&mut self, point: Point, color: Rgb565, alpha: u8) {
        if self.area.contains(point) {
            self.inner.blend_pixel(point, color, alpha);
        }
    }
}
