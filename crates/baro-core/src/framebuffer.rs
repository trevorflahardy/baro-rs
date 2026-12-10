//! PSRAM-backed framebuffer that sends the panel only what changed.
//!
//! All page drawing targets this RAM buffer instead of the display. A page
//! clears its area and redraws it; at flush time each drawn row is compared
//! with the copy of what the panel shows, and the rows that differ are sent
//! as a few rectangles ("bands"), each in one transfer.
//!
//! Pixels are kept as raw RGB565 words, so clearing is a slice fill,
//! comparing two rows is a memory compare and a band reaches the panel as
//! whole row slices ([`PanelRows`]) instead of pixel by pixel.
//!
//! Every band starts on an even pixel and spans an even number of pixels in
//! both directions (when the panel itself has even sides). Some AMOLED
//! controllers (the CO5300) ignore windows that do not; aligning on every
//! panel costs at most one extra row and column per band.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;
use core::convert::Infallible;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::pixelcolor::raw::RawU16;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use log::trace;

use crate::diagnostics::render_profile::{self, Section};
use crate::display_profile::DisplayProfile;
use crate::ui::gfx::{Canvas, OPAQUE, blend};

/// Granularity, in pixels, of the regions [`FrameBuffer::flush`] sends.
const FLUSH_ALIGNMENT_PX: usize = 2;

/// What opening one more window on the panel is taken to cost, in pixels
/// sent. Two changed regions go out as one band when that resends fewer
/// unchanged pixels than this.
const BAND_MERGE_COST_PX: usize = 512;

/// The raw RGB565 word of `color`.
#[inline]
fn raw_of(color: Rgb565) -> u16 {
    RawU16::from(color).into_inner()
}

/// The colour of a raw RGB565 word.
#[inline]
fn color_of(raw: u16) -> Rgb565 {
    Rgb565::from(RawU16::new(raw))
}

/// A panel that is written a rectangle of whole rows at a time.
pub trait PanelRows {
    type Error;

    /// Write `rows`, top to bottom, into `area` of the panel. Each row holds
    /// one native-endian RGB565 word per pixel of the area's width.
    fn write_rows<'a, I>(&mut self, area: &Rectangle, rows: I) -> Result<(), Self::Error>
    where
        I: Iterator<Item = &'a [u16]>;
}

/// Any draw target as a [`PanelRows`], written through `fill_contiguous`:
/// for the simulator and tests, where speed does not matter.
pub struct ByPixel<'a, D>(pub &'a mut D);

impl<D> PanelRows for ByPixel<'_, D>
where
    D: DrawTarget<Color = Rgb565>,
{
    type Error = D::Error;

    fn write_rows<'a, I>(&mut self, area: &Rectangle, rows: I) -> Result<(), Self::Error>
    where
        I: Iterator<Item = &'a [u16]>,
    {
        let colors = rows.flat_map(|row| row.iter().copied().map(color_of));
        self.0.fill_contiguous(area, colors)
    }
}

/// A span of rows, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RowRange {
    first: usize,
    last: usize,
}

impl RowRange {
    /// The smallest range that holds `self` and `other`.
    fn union(self, other: Self) -> Self {
        Self {
            first: self.first.min(other.first),
            last: self.last.max(other.last),
        }
    }

    /// `range` grown to hold `other` as well.
    fn joined(range: Option<Self>, other: Self) -> Self {
        range.map_or(other, |range| range.union(other))
    }
}

/// A rectangle of pixels, all four bounds included: the bounding box of a
/// change, or a band on its way to the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DirtyRect {
    min_x: usize,
    min_y: usize,
    max_x: usize,
    max_y: usize,
}

impl DirtyRect {
    /// The smallest rect that holds `self` and `other`.
    fn union(self, other: Self) -> Self {
        Self {
            min_x: self.min_x.min(other.min_x),
            min_y: self.min_y.min(other.min_y),
            max_x: self.max_x.max(other.max_x),
            max_y: self.max_y.max(other.max_y),
        }
    }

    fn width(self) -> usize {
        self.max_x - self.min_x + 1
    }

    fn height(self) -> usize {
        self.max_y - self.min_y + 1
    }

    fn pixel_count(self) -> usize {
        self.width() * self.height()
    }

    /// Whether sending `self` and `other` as one rect costs no more than
    /// sending them apart, counting [`BAND_MERGE_COST_PX`] for the second
    /// window.
    fn merges_with(self, other: Self) -> bool {
        self.union(other).pixel_count()
            <= self.pixel_count() + other.pixel_count() + BAND_MERGE_COST_PX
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

    fn area(self) -> Rectangle {
        Rectangle::new(
            Point::new(self.min_x as i32, self.min_y as i32),
            Size::new(self.width() as u32, self.height() as u32),
        )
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
/// comparing the two at flush time sends only the rows that ended up
/// different.
pub struct FrameBuffer {
    /// The frame being drawn, as raw RGB565 words in row order.
    pixels: Vec<u16>,
    /// What the panel currently shows: the frame as of the last flush.
    shown: Vec<u16>,
    width: usize,
    height: usize,
    /// Rows drawn on since the frame was last cleared. Every other row holds
    /// `background`, so the next clear only has to fill these.
    inked: Option<RowRange>,
    /// Rows cleared since the last flush: with `inked`, the rows that may
    /// differ from what the panel shows.
    cleared: Option<RowRange>,
    /// The colour the frame was last cleared to, once it has been.
    background: Option<u16>,
    /// Whether `shown` matches the panel. A panel powers up with whatever
    /// its memory held, so until the first whole frame is sent it does not.
    panel_synced: bool,
}

impl FrameBuffer {
    /// Allocate a framebuffer for `profile`, filled with black pixels.
    ///
    /// The allocation lands in PSRAM via the global allocator.
    pub fn new(profile: &DisplayProfile) -> Self {
        let black = raw_of(Rgb565::BLACK);
        Self {
            pixels: vec![black; profile.pixel_count()],
            shown: vec![black; profile.pixel_count()],
            width: profile.width_px() as usize,
            height: profile.height_px() as usize,
            inked: None,
            cleared: None,
            background: Some(black),
            panel_synced: false,
        }
    }

    /// Note that rows `first..=last` were drawn on.
    #[inline]
    fn ink_rows(&mut self, first: usize, last: usize) {
        self.inked = Some(RowRange::joined(self.inked, RowRange { first, last }));
    }

    /// The pixels of row `y` from column `x_start` up to `x_end`.
    #[inline]
    fn row_span(&self, y: usize, x_start: usize, x_end: usize) -> core::ops::Range<usize> {
        y * self.width + x_start..y * self.width + x_end
    }

    /// Set the on-surface part of columns `x_start..x_end` of row `y`.
    fn fill_span(&mut self, x_start: i32, x_end: i32, y: i32, raw: u16) {
        let Some((y, columns)) = self.visible_span(x_start, x_end, y) else {
            return;
        };
        let span = self.row_span(y, columns.start, columns.end);
        self.pixels[span].fill(raw);
        self.ink_rows(y, y);
    }

    /// The part of columns `x_start..x_end` of row `y` that is on the
    /// surface, or `None` when none of it is.
    fn visible_span(
        &self,
        x_start: i32,
        x_end: i32,
        y: i32,
    ) -> Option<(usize, core::ops::Range<usize>)> {
        let y = usize::try_from(y).ok().filter(|y| *y < self.height)?;
        let start = usize::try_from(x_start.max(0)).ok()?;
        let end = usize::try_from(x_end).ok()?.min(self.width);
        (start < end).then_some((y, start..end))
    }

    /// Send the panel the rows that differ from what it shows.
    ///
    /// Changed rows go out as bands: rectangles grown to even boundaries,
    /// each as wide as its rows' changes reach. If nothing changed, this is
    /// a no-op. The first flush sends the whole frame, because the panel's
    /// contents are unknown until then. Returns the size of the box around
    /// everything sent, `None` when nothing was.
    pub fn flush<P>(&mut self, panel: &mut P) -> Result<Option<Size>, P::Error>
    where
        P: PanelRows,
    {
        if !self.panel_synced {
            self.flush_all(panel)?;
            return Ok(Some(Size::new(self.width as u32, self.height as u32)));
        }
        let Some(rows) = self.unsent_rows() else {
            return Ok(None);
        };
        // A page clears its area and redraws it, so most rows end up exactly
        // as the panel already shows them. Send only what differs.
        let mut sent: Option<DirtyRect> = None;
        let mut band: Option<DirtyRect> = None;
        for y in rows.first..=rows.last {
            let Some(changed) = self.changed_in_row(y) else {
                continue;
            };
            band = Some(match band {
                Some(open) if open.merges_with(changed) => open.union(changed),
                Some(open) => {
                    sent = Some(self.send_band(open, sent, panel)?);
                    changed
                }
                None => changed,
            });
        }
        if let Some(open) = band {
            sent = Some(self.send_band(open, sent, panel)?);
        }
        // Rows a failed send leaves different are found again by the next
        // flush: the ranges are only forgotten here.
        self.cleared = None;
        Ok(sent.map(|sent| sent.area().size))
    }

    /// Send one band, aligned, and note that the panel now shows it.
    /// Returns the box around it and everything `sent` before.
    fn send_band<P>(
        &mut self,
        band: DirtyRect,
        sent: Option<DirtyRect>,
        panel: &mut P,
    ) -> Result<DirtyRect, P::Error>
    where
        P: PanelRows,
    {
        let _section = render_profile::enter(Section::Send);
        let band = band.aligned(self.width, self.height);
        trace!(
            "Flushing {}x{} band at ({}, {})",
            band.width(),
            band.height(),
            band.min_x,
            band.min_y
        );
        let pixels = &self.pixels;
        let stride = self.width;
        let rows = (band.min_y..=band.max_y)
            .map(|y| &pixels[y * stride + band.min_x..=y * stride + band.max_x]);
        panel.write_rows(&band.area(), rows)?;

        for y in band.min_y..=band.max_y {
            let span = self.row_span(y, band.min_x, band.max_x + 1);
            self.shown[span.clone()].copy_from_slice(&self.pixels[span]);
        }
        Ok(sent.map_or(band, |sent| sent.union(band)))
    }

    /// Send the whole frame, whatever the panel is thought to show. For
    /// targets whose contents were changed behind the framebuffer's back.
    pub fn flush_all<P>(&mut self, panel: &mut P) -> Result<(), P::Error>
    where
        P: PanelRows,
    {
        let _section = render_profile::enter(Section::Send);
        let area = Rectangle::new(
            Point::zero(),
            Size::new(self.width as u32, self.height as u32),
        );
        panel.write_rows(&area, self.pixels.chunks_exact(self.width))?;
        self.cleared = None;
        self.shown.copy_from_slice(&self.pixels);
        self.panel_synced = true;
        Ok(())
    }

    /// Rows that may differ from what the panel shows.
    fn unsent_rows(&self) -> Option<RowRange> {
        match (self.cleared, self.inked) {
            (Some(cleared), Some(inked)) => Some(cleared.union(inked)),
            (rows, None) | (None, rows) => rows,
        }
    }

    /// The pixels of row `y` that differ from what the panel shows, first to
    /// last, or `None` when the row is unchanged.
    fn changed_in_row(&self, y: usize) -> Option<DirtyRect> {
        let _section = render_profile::enter(Section::Compare);
        let span = self.row_span(y, 0, self.width);
        let drawn = &self.pixels[span.clone()];
        let shown = &self.shown[span];
        if drawn == shown {
            return None;
        }
        let differs = |(a, b): (&u16, &u16)| a != b;
        let first = drawn.iter().zip(shown).position(differs)?;
        let last = drawn.iter().zip(shown).rposition(differs)?;
        Some(DirtyRect {
            min_x: first,
            min_y: y,
            max_x: last,
            max_y: y,
        })
    }

    /// Whether a flush now would send anything: the drawn frame differs from
    /// what the panel shows. Costs the comparison a flush makes.
    pub fn differs_from_panel(&self) -> bool {
        !self.panel_synced
            || self.unsent_rows().is_some_and(|rows| {
                (rows.first..=rows.last).any(|y| self.changed_in_row(y).is_some())
            })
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
            .map_or(Rgb565::BLACK, |index| color_of(self.pixels[index]))
    }

    #[inline]
    fn index_of(&self, point: Point) -> Option<usize> {
        let x = usize::try_from(point.x).ok()?;
        let y = usize::try_from(point.y).ok()?;
        (x < self.width && y < self.height).then_some(y * self.width + x)
    }
}

impl Canvas for FrameBuffer {
    #[inline]
    fn blend_pixel(&mut self, point: Point, color: Rgb565, alpha: u8) {
        if let Some(index) = self.index_of(point) {
            self.pixels[index] = match alpha {
                OPAQUE => raw_of(color),
                _ => raw_of(blend(color_of(self.pixels[index]), color, alpha)),
            };
            self.ink_rows(point.y as usize, point.y as usize);
        }
    }

    fn fill_row(&mut self, x_start: i32, x_end: i32, y: i32, color: Rgb565) {
        self.fill_span(x_start, x_end, y, raw_of(color));
    }

    fn blend_row(&mut self, x_start: i32, x_end: i32, y: i32, color: Rgb565, alpha: u8) {
        if alpha == OPAQUE {
            return self.fill_span(x_start, x_end, y, raw_of(color));
        }
        let Some((y, columns)) = self.visible_span(x_start, x_end, y) else {
            return;
        };
        let span = self.row_span(y, columns.start, columns.end);
        for pixel in &mut self.pixels[span] {
            *pixel = raw_of(blend(color_of(*pixel), color, alpha));
        }
        self.ink_rows(y, y);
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
        for Pixel(point, color) in pixels {
            if let Some(index) = self.index_of(point) {
                self.pixels[index] = raw_of(color);
                self.ink_rows(point.y as usize, point.y as usize);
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
                    self.pixels[y * w + x] = raw_of(color);
                }
            }
            if y < h {
                self.ink_rows(y, y);
            }
        }
        Ok(())
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Self::Color) -> Result<(), Self::Error> {
        // Ends are worked out in i64, so an area that reaches past what an
        // i32 holds keeps its visible part instead of wrapping around.
        let end = |start: i32, length: u32, limit: usize| {
            (i64::from(start) + i64::from(length)).clamp(0, limit as i64) as i32
        };
        let x_end = end(area.top_left.x, area.size.width, self.width);
        let y_end = end(area.top_left.y, area.size.height, self.height);
        for y in area.top_left.y.max(0)..y_end {
            self.fill_span(area.top_left.x, x_end, y, raw_of(color));
        }
        Ok(())
    }

    fn clear(&mut self, color: Self::Color) -> Result<(), Self::Error> {
        let _section = render_profile::enter(Section::Clear);
        let raw = raw_of(color);
        // Rows not drawn on since the last clear to this colour still hold
        // it; on a page that leaves part of the glass empty that is memory
        // neither written here nor compared at the next flush.
        let rows = if self.background == Some(raw) {
            self.inked.take()
        } else {
            self.height
                .checked_sub(1)
                .map(|last| RowRange { first: 0, last })
        };
        self.background = Some(raw);
        self.inked = None;
        if let Some(rows) = rows {
            let span =
                self.row_span(rows.first, 0, 0).start..self.row_span(rows.last + 1, 0, 0).start;
            self.pixels[span].fill(raw);
            self.cleared = Some(RowRange::joined(self.cleared, rows));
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

    /// Records the area of every write it receives, and checks that each
    /// brings one row of the area's width per row of its height.
    #[derive(Default)]
    struct RecordingPanel {
        writes: Vec<Rectangle>,
    }

    impl PanelRows for RecordingPanel {
        type Error = Infallible;

        fn write_rows<'a, I>(&mut self, area: &Rectangle, rows: I) -> Result<(), Self::Error>
        where
            I: Iterator<Item = &'a [u16]>,
        {
            let width = area.size.width as usize;
            assert!(
                rows.map(<[u16]>::len)
                    .eq((0..area.size.height).map(|_| width))
            );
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
    fn changes_far_apart_are_sent_as_separate_bands() {
        let mut frame = FrameBuffer::new(&DisplayProfile::ROUND_466);
        let mut panel = RecordingPanel::default();
        let _ = frame.flush(&mut panel);

        let _ = frame.fill_solid(&square(Point::new(20, 100)), Rgb565::WHITE);
        let _ = frame.fill_solid(&square(Point::new(400, 300)), Rgb565::WHITE);
        let flushed = frame.flush(&mut panel);

        assert_eq!(
            panel.writes[1..],
            [square(Point::new(20, 100)), square(Point::new(400, 300))]
        );
        // The reported box is the one around both bands.
        assert_eq!(flushed, Ok(Some(Size::new(390, 210))));
    }

    #[test]
    fn changes_close_together_are_sent_as_one_band() {
        let mut frame = FrameBuffer::new(&DisplayProfile::ROUND_466);
        let mut panel = RecordingPanel::default();
        let _ = frame.flush(&mut panel);

        // Two squares four rows apart: resending the 40 pixels between them
        // is cheaper than opening a second window.
        let _ = frame.fill_solid(&square(Point::new(100, 100)), Rgb565::WHITE);
        let _ = frame.fill_solid(&square(Point::new(100, 114)), Rgb565::WHITE);
        let _ = frame.flush(&mut panel);

        assert_eq!(
            panel.writes[1..],
            [Rectangle::new(Point::new(100, 100), Size::new(10, 24))]
        );
    }

    #[test]
    fn a_band_is_as_wide_as_its_own_rows_changes() {
        let mut frame = FrameBuffer::new(&DisplayProfile::ROUND_466);
        let mut panel = RecordingPanel::default();
        let _ = frame.flush(&mut panel);

        // A wide stroke far above a small mark: one box around both would
        // resend the full width for every row between them.
        let wide = Rectangle::new(Point::new(0, 10), Size::new(466, 2));
        let _ = frame.fill_solid(&wide, Rgb565::WHITE);
        let _ = frame.fill_solid(&square(Point::new(200, 200)), Rgb565::WHITE);
        let _ = frame.flush(&mut panel);

        assert_eq!(panel.writes[1..], [wide, square(Point::new(200, 200))]);
    }

    #[test]
    fn clearing_to_another_colour_reaches_rows_never_drawn_on() {
        let mut frame = FrameBuffer::new(&DisplayProfile::ROUND_466);
        let mut panel = RecordingPanel::default();
        let _ = frame.flush(&mut panel);

        let _ = frame.clear(Rgb565::RED);
        assert_eq!(frame.pixel(Point::new(465, 465)), Rgb565::RED);
        let whole_panel = DisplayProfile::ROUND_466.size();
        assert_eq!(frame.flush(&mut panel), Ok(Some(whole_panel)));
    }

    #[test]
    fn clearing_erases_what_was_drawn_since_the_last_clear() {
        let mut frame = FrameBuffer::new(&DisplayProfile::ROUND_466);
        let mut panel = RecordingPanel::default();
        let _ = frame.flush(&mut panel);

        let _ = frame.fill_solid(&square(Point::new(100, 100)), Rgb565::WHITE);
        let _ = frame.flush(&mut panel);
        let _ = frame.clear(Rgb565::BLACK);
        assert_eq!(frame.pixel(Point::new(105, 105)), Rgb565::BLACK);
        assert!(frame.differs_from_panel());
        let _ = frame.flush(&mut panel);
        assert_eq!(panel.writes.last(), Some(&square(Point::new(100, 100))));
        assert!(!frame.differs_from_panel());
    }

    #[test]
    fn drawing_off_the_surface_is_ignored() {
        let mut frame = FrameBuffer::new(&DisplayProfile::ROUND_466);
        let mut panel = RecordingPanel::default();
        let _ = frame.flush(&mut panel);

        let off_every_edge = Rectangle::new(Point::new(-20, -20), Size::new(600, 600));
        let _ = frame.fill_solid(&off_every_edge, Rgb565::WHITE);
        frame.fill_row(-5, 900, 700, Rgb565::RED);
        frame.blend_row(470, 480, 3, Rgb565::RED, 128);
        frame.blend_pixel(Point::new(-1, 0), Rgb565::RED, 128);
        let far = Rectangle::new(Point::new(i32::MAX - 2, 0), Size::new(u32::MAX, 4));
        let _ = frame.fill_solid(&far, Rgb565::RED);

        assert_eq!(frame.pixel(Point::zero()), Rgb565::WHITE);
        assert_eq!(frame.pixel(Point::new(465, 465)), Rgb565::WHITE);
        let whole_panel = DisplayProfile::ROUND_466.size();
        assert_eq!(frame.flush(&mut panel), Ok(Some(whole_panel)));
    }

    #[test]
    fn a_draw_target_can_stand_in_for_a_panel() {
        struct Counting(usize);
        impl OriginDimensions for Counting {
            fn size(&self) -> Size {
                DisplayProfile::ROUND_466.size()
            }
        }
        impl DrawTarget for Counting {
            type Color = Rgb565;
            type Error = Infallible;

            fn draw_iter<I>(&mut self, _pixels: I) -> Result<(), Self::Error>
            where
                I: IntoIterator<Item = Pixel<Self::Color>>,
            {
                Ok(())
            }

            fn fill_contiguous<I>(
                &mut self,
                _area: &Rectangle,
                colors: I,
            ) -> Result<(), Self::Error>
            where
                I: IntoIterator<Item = Self::Color>,
            {
                self.0 += colors
                    .into_iter()
                    .filter(|color| *color == Rgb565::WHITE)
                    .count();
                Ok(())
            }
        }

        let mut frame = FrameBuffer::new(&DisplayProfile::ROUND_466);
        let mut target = Counting(0);
        let _ = frame.fill_solid(&square(Point::new(100, 100)), Rgb565::WHITE);
        let _ = frame.flush(&mut ByPixel(&mut target));
        assert_eq!(target.0, 100);
    }

    #[test]
    fn shown_location_points_at_the_flushed_frame() {
        let mut frame = FrameBuffer::new(&DisplayProfile::ROUND_466);
        let mut panel = RecordingPanel::default();
        let _ = frame.fill_solid(&square(Point::zero()), Rgb565::WHITE);
        let location = frame.shown_location();
        assert_eq!((location.width_px, location.height_px), (466, 466));

        // SAFETY: the address is the start of `shown`, which holds at least
        // one pixel word and outlives this read.
        let first_pixel = || color_of(unsafe { (location.address as *const u16).read() });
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
