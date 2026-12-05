//! PSRAM-backed framebuffer with per-pixel change detection.
//!
//! All page drawing targets this RAM buffer instead of the SPI display.
//! After drawing completes, only the rectangular region containing changed
//! pixels is flushed to the hardware display in a single SPI transaction.
//!
//! The flushed region always starts on an even pixel and spans an even number
//! of pixels in both directions (when the panel itself has even sides). Some
//! AMOLED controllers (the CO5300) ignore windows that do not; aligning on
//! every panel costs at most one extra row and column per flush.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;
use core::convert::Infallible;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use log::debug;

use crate::display_profile::DisplayProfile;

/// Granularity, in pixels, of the region [`FrameBuffer::flush`] sends.
const FLUSH_ALIGNMENT_PX: usize = 2;

/// Bounding box of pixels that have changed since the last flush.
#[derive(Debug, Clone, Copy)]
struct DirtyRect {
    min_x: usize,
    min_y: usize,
    max_x: usize,
    max_y: usize,
}

impl DirtyRect {
    /// Expand the dirty region to include the given pixel coordinate.
    fn expand(&mut self, x: usize, y: usize) {
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x);
        self.max_y = self.max_y.max(y);
    }

    /// Grow the rect outward to [`FLUSH_ALIGNMENT_PX`] boundaries, staying
    /// inside a `width` x `height` panel.
    fn aligned(self, width: usize, height: usize) -> Self {
        let align_end = |max: usize, limit: usize| {
            let end = (max / FLUSH_ALIGNMENT_PX + 1) * FLUSH_ALIGNMENT_PX;
            end.min(limit) - 1
        };
        Self {
            min_x: self.min_x / FLUSH_ALIGNMENT_PX * FLUSH_ALIGNMENT_PX,
            min_y: self.min_y / FLUSH_ALIGNMENT_PX * FLUSH_ALIGNMENT_PX,
            max_x: align_end(self.max_x, width),
            max_y: align_end(self.max_y, height),
        }
    }

    /// Create a new dirty rect covering a single pixel.
    fn from_point(x: usize, y: usize) -> Self {
        Self {
            min_x: x,
            min_y: y,
            max_x: x,
            max_y: y,
        }
    }
}

/// PSRAM-backed framebuffer implementing `DrawTarget<Color = Rgb565>`.
///
/// Heap-allocates two bytes per pixel of the given [`DisplayProfile`]
/// (153,600 bytes for 320x240, 115,200 bytes for 240x240). Tracks a dirty
/// bounding box so that only changed pixels are flushed to the hardware
/// display.
pub struct FrameBuffer {
    pixels: Vec<Rgb565>,
    width: usize,
    height: usize,
    dirty: Option<DirtyRect>,
}

impl FrameBuffer {
    /// Allocate a framebuffer for `profile`, filled with black pixels.
    ///
    /// The allocation lands in PSRAM via the global allocator.
    pub fn new(profile: &DisplayProfile) -> Self {
        Self {
            pixels: vec![Rgb565::BLACK; profile.pixel_count()],
            width: profile.width_px() as usize,
            height: profile.height_px() as usize,
            dirty: None,
        }
    }

    /// Write a single pixel, expanding the dirty rect only if the color changed.
    #[inline]
    fn set_pixel(&mut self, x: usize, y: usize, color: Rgb565) {
        let idx = y * self.width + x;
        if self.pixels[idx] != color {
            self.pixels[idx] = color;
            match &mut self.dirty {
                Some(rect) => rect.expand(x, y),
                None => self.dirty = Some(DirtyRect::from_point(x, y)),
            }
        }
    }

    /// Flush the dirty region to a hardware display, then reset the dirty state.
    ///
    /// Only the bounding rectangle of changed pixels, grown to even
    /// boundaries, is sent via `fill_contiguous`. If nothing changed, this is
    /// a no-op.
    pub fn flush<D>(&mut self, display: &mut D) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb565>,
    {
        let Some(rect) = self.dirty.take() else {
            return Ok(());
        };
        let rect = rect.aligned(self.width, self.height);

        let width = rect.max_x - rect.min_x + 1;
        let height = rect.max_y - rect.min_y + 1;

        debug!(
            "Flushing {}x{} dirty region at ({}, {})",
            width, height, rect.min_x, rect.min_y
        );

        let area = Rectangle::new(
            Point::new(rect.min_x as i32, rect.min_y as i32),
            Size::new(width as u32, height as u32),
        );

        // Borrow the pixel slice so the closure captures a shared reference,
        // avoiding the `FnMut` escaping-reference issue with `&mut self`.
        let pixels = &self.pixels;
        let stride = self.width;
        let pixel_iter = (rect.min_y..=rect.max_y).flat_map(move |y| {
            let row_start = y * stride + rect.min_x;
            pixels[row_start..row_start + width].iter().copied()
        });

        display.fill_contiguous(&area, pixel_iter)
    }
}

impl OriginDimensions for FrameBuffer {
    fn size(&self) -> Size {
        Size::new(self.width as u32, self.height as u32)
    }
}

impl DrawTarget for FrameBuffer {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        let w = self.width;
        let h = self.height;

        for Pixel(coord, color) in pixels {
            let x = coord.x;
            let y = coord.y;
            if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                self.set_pixel(x as usize, y as usize, color);
            }
        }
        Ok(())
    }

    fn fill_contiguous<I>(&mut self, area: &Rectangle, colors: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Self::Color>,
    {
        let w = self.width;
        let h = self.height;

        // Clamp the area to display bounds
        let area_x = area.top_left.x.max(0) as usize;
        let area_y = area.top_left.y.max(0) as usize;
        let area_w = area.size.width as usize;
        let area_h = area.size.height as usize;

        let mut colors = colors.into_iter();
        for row in 0..area_h {
            let y = area_y + row;
            for col in 0..area_w {
                let x = area_x + col;
                if let Some(color) = colors.next()
                    && x < w
                    && y < h
                {
                    self.set_pixel(x, y, color);
                }
            }
        }
        Ok(())
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Self::Color) -> Result<(), Self::Error> {
        let w = self.width;
        let h = self.height;

        // Clamp in i64 so areas starting off the top/left edge keep only
        // their visible part instead of wrapping around.
        let clamp = |start: i32, len: u32, limit: usize| -> (usize, usize) {
            let limit = limit as i64;
            let first = (start as i64).clamp(0, limit);
            let last = (start as i64 + len as i64).clamp(0, limit);
            (first as usize, last as usize)
        };
        let (x_start, x_end) = clamp(area.top_left.x, area.size.width, w);
        let (y_start, y_end) = clamp(area.top_left.y, area.size.height, h);

        for y in y_start..y_end {
            for x in x_start..x_end {
                self.set_pixel(x, y, color);
            }
        }
        Ok(())
    }

    fn clear(&mut self, color: Self::Color) -> Result<(), Self::Error> {
        let w = self.width;
        let h = self.height;

        for y in 0..h {
            for x in 0..w {
                self.set_pixel(x, y, color);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(min_x: usize, min_y: usize, max_x: usize, max_y: usize) -> DirtyRect {
        DirtyRect {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }

    #[test]
    fn dirty_region_grows_to_even_start_and_size() {
        let aligned = rect(3, 5, 6, 8).aligned(466, 466);
        assert_eq!(
            (aligned.min_x, aligned.min_y, aligned.max_x, aligned.max_y),
            (2, 4, 7, 9)
        );
    }

    #[test]
    fn aligned_region_already_even_is_unchanged() {
        let aligned = rect(2, 4, 7, 9).aligned(466, 466);
        assert_eq!(
            (aligned.min_x, aligned.min_y, aligned.max_x, aligned.max_y),
            (2, 4, 7, 9)
        );
    }

    #[test]
    fn aligned_region_never_leaves_the_panel() {
        let aligned = rect(464, 464, 465, 465).aligned(466, 466);
        assert_eq!((aligned.max_x, aligned.max_y), (465, 465));
        let odd_panel = rect(0, 0, 238, 238).aligned(239, 239);
        assert_eq!((odd_panel.max_x, odd_panel.max_y), (238, 238));
    }
}
