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
use crate::ui::gfx::{Canvas, blend};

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

/// Where the frame the panel shows sits in memory.
///
/// A debug probe reads these bytes off a running device to make a screenshot:
/// `width_px * height_px` pixels in row order, each a native-endian RGB565
/// word. The address stays valid for as long as the [`FrameBuffer`] lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameLocation {
    pub address: usize,
    pub width_px: u32,
    pub height_px: u32,
}

/// PSRAM-backed framebuffer implementing `DrawTarget<Color = Rgb565>`.
///
/// Heap-allocates two buffers of two bytes per pixel of the given
/// [`DisplayProfile`]: the frame being drawn and the frame the panel shows
/// (434,312 bytes each at 466x466). Pages clear their area and redraw it;
/// comparing the two at flush time sends only the pixels that ended up
/// different.
pub struct FrameBuffer {
    pixels: Vec<Rgb565>,
    /// What the panel currently shows: the frame as of the last flush.
    shown: Vec<Rgb565>,
    width: usize,
    height: usize,
    dirty: Option<DirtyRect>,
    /// Whether `shown` matches the panel. A panel powers up with whatever
    /// its memory held, so until the first whole frame is sent it does not.
    panel_synced: bool,
}

impl FrameBuffer {
    /// Allocate a framebuffer for `profile`, filled with black pixels.
    ///
    /// The allocation lands in PSRAM via the global allocator.
    pub fn new(profile: &DisplayProfile) -> Self {
        Self {
            pixels: vec![Rgb565::BLACK; profile.pixel_count()],
            shown: vec![Rgb565::BLACK; profile.pixel_count()],
            width: profile.width_px() as usize,
            height: profile.height_px() as usize,
            dirty: None,
            panel_synced: false,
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
    /// a no-op. The first flush sends the whole frame, because the panel's
    /// contents are unknown until then. Returns the size of the rectangle
    /// sent, `None` when nothing was.
    pub fn flush<D>(&mut self, display: &mut D) -> Result<Option<Size>, D::Error>
    where
        D: DrawTarget<Color = Rgb565>,
    {
        if !self.panel_synced {
            self.flush_all(display)?;
            return Ok(Some(Size::new(self.width as u32, self.height as u32)));
        }
        let Some(touched) = self.dirty.take() else {
            return Ok(None);
        };
        // A page clears its area and redraws it, so most touched pixels end
        // up exactly as the panel already shows them. Send only what differs.
        let Some(rect) = self.changed_within(touched) else {
            return Ok(None);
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

        display.fill_contiguous(&area, pixel_iter)?;

        for y in rect.min_y..=rect.max_y {
            let row = y * stride + rect.min_x..y * stride + rect.min_x + width;
            self.shown[row.clone()].copy_from_slice(&self.pixels[row]);
        }
        Ok(Some(area.size))
    }

    /// Send the whole frame, whatever the panel is thought to show. For
    /// targets whose contents were changed behind the framebuffer's back.
    pub fn flush_all<D>(&mut self, display: &mut D) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb565>,
    {
        let area = Rectangle::new(
            Point::zero(),
            Size::new(self.width as u32, self.height as u32),
        );
        display.fill_contiguous(&area, self.pixels.iter().copied())?;
        self.dirty = None;
        self.shown.copy_from_slice(&self.pixels);
        self.panel_synced = true;
        Ok(())
    }

    /// Bounding box of the pixels inside `touched` that differ from what the
    /// panel shows, or `None` when the frame is unchanged.
    fn changed_within(&self, touched: DirtyRect) -> Option<DirtyRect> {
        let mut changed: Option<DirtyRect> = None;
        for y in touched.min_y..=touched.max_y {
            let row = y * self.width + touched.min_x..=y * self.width + touched.max_x;
            let drawn = &self.pixels[row.clone()];
            let shown = &self.shown[row];
            let Some(first) = drawn.iter().zip(shown).position(|(a, b)| a != b) else {
                continue;
            };
            let last = drawn
                .iter()
                .zip(shown)
                .rposition(|(a, b)| a != b)
                .unwrap_or(first);
            for x in [touched.min_x + first, touched.min_x + last] {
                match &mut changed {
                    Some(rect) => rect.expand(x, y),
                    None => changed = Some(DirtyRect::from_point(x, y)),
                }
            }
        }
        changed
    }

    /// Where the frame as of the last flush is stored.
    pub fn shown_location(&self) -> FrameLocation {
        FrameLocation {
            address: self.shown.as_ptr() as usize,
            width_px: self.width as u32,
            height_px: self.height as u32,
        }
    }

    /// Colour currently drawn at `point`; black outside the surface.
    pub fn pixel(&self, point: Point) -> Rgb565 {
        self.index_of(point)
            .map_or(Rgb565::BLACK, |index| self.pixels[index])
    }

    fn index_of(&self, point: Point) -> Option<usize> {
        let x = usize::try_from(point.x).ok()?;
        let y = usize::try_from(point.y).ok()?;
        (x < self.width && y < self.height).then_some(y * self.width + x)
    }
}

impl Canvas for FrameBuffer {
    fn blend_pixel(&mut self, point: Point, color: Rgb565, alpha: u8) {
        if let Some(index) = self.index_of(point) {
            let blended = blend(self.pixels[index], color, alpha);
            self.set_pixel(point.x as usize, point.y as usize, blended);
        }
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

    /// Records the area of every write it receives.
    #[derive(Default)]
    struct RecordingPanel {
        writes: Vec<Rectangle>,
    }

    impl OriginDimensions for RecordingPanel {
        fn size(&self) -> Size {
            DisplayProfile::ROUND_466.size()
        }
    }

    impl DrawTarget for RecordingPanel {
        type Color = Rgb565;
        type Error = Infallible;

        fn draw_iter<I>(&mut self, _pixels: I) -> Result<(), Self::Error>
        where
            I: IntoIterator<Item = Pixel<Self::Color>>,
        {
            Ok(())
        }

        fn fill_contiguous<I>(&mut self, area: &Rectangle, _colors: I) -> Result<(), Self::Error>
        where
            I: IntoIterator<Item = Self::Color>,
        {
            self.writes.push(*area);
            Ok(())
        }
    }

    fn square(top_left: Point) -> Rectangle {
        Rectangle::new(top_left, Size::new(10, 10))
    }

    #[test]
    fn redrawing_the_same_frame_sends_nothing() {
        let mut frame = FrameBuffer::new(&DisplayProfile::ROUND_466);
        let mut panel = RecordingPanel::default();
        let draw = |frame: &mut FrameBuffer| {
            let _ = frame.clear(Rgb565::BLACK);
            let _ = frame.fill_solid(&square(Point::new(100, 100)), Rgb565::WHITE);
        };

        draw(&mut frame);
        let _ = frame.flush(&mut panel);
        draw(&mut frame);
        let _ = frame.flush(&mut panel);
        assert_eq!(panel.writes.len(), 1);
    }

    #[test]
    fn the_first_flush_sends_the_whole_frame() {
        let mut frame = FrameBuffer::new(&DisplayProfile::ROUND_466);
        let mut panel = RecordingPanel::default();
        let whole_panel = Rectangle::new(Point::zero(), DisplayProfile::ROUND_466.size());

        // The panel powers up showing whatever its memory held, so even an
        // untouched frame has to be sent once.
        assert_eq!(frame.flush(&mut panel), Ok(Some(whole_panel.size)));
        assert_eq!(panel.writes, [whole_panel]);

        let _ = frame.fill_solid(&square(Point::new(100, 100)), Rgb565::WHITE);
        let _ = frame.flush(&mut panel);
        assert_eq!(panel.writes.last(), Some(&square(Point::new(100, 100))));
    }

    #[test]
    fn a_full_redraw_sends_only_the_part_that_changed() {
        let mut frame = FrameBuffer::new(&DisplayProfile::ROUND_466);
        let mut panel = RecordingPanel::default();
        let draw = |frame: &mut FrameBuffer, marker: Point| {
            let _ = frame.clear(Rgb565::BLACK);
            let _ = frame.fill_solid(&square(Point::new(100, 100)), Rgb565::WHITE);
            let _ = frame.fill_solid(&square(marker), Rgb565::RED);
        };

        draw(&mut frame, Point::new(300, 300));
        let _ = frame.flush(&mut panel);
        draw(&mut frame, Point::new(304, 300));
        let _ = frame.flush(&mut panel);

        // The marker moved four pixels right: its old left edge and its new
        // right edge changed, the white square and everything else did not.
        assert_eq!(
            panel.writes.last(),
            Some(&Rectangle::new(Point::new(300, 300), Size::new(14, 10)))
        );
    }

    #[test]
    fn shown_location_points_at_the_flushed_frame() {
        let mut frame = FrameBuffer::new(&DisplayProfile::ROUND_466);
        let mut panel = RecordingPanel::default();
        let _ = frame.fill_solid(&square(Point::zero()), Rgb565::WHITE);
        let location = frame.shown_location();
        assert_eq!((location.width_px, location.height_px), (466, 466));

        // SAFETY: the address is the start of `shown`, which holds at least
        // one pixel and outlives this read.
        let first_pixel = || unsafe { (location.address as *const Rgb565).read() };
        assert_eq!(first_pixel(), Rgb565::BLACK);
        let _ = frame.flush(&mut panel);
        assert_eq!(first_pixel(), Rgb565::WHITE);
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
