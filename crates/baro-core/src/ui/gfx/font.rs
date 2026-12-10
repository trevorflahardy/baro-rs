//! Anti-aliased text from pre-rasterised coverage atlases.
//!
//! `build.rs` renders each size of the typeface into a glyph table and a
//! packed 4-bit coverage bitmap. Drawing a string is a table lookup and one
//! blend per covered pixel: no TrueType parsing, no heap, no floating point.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;

use super::blend::OPAQUE;
use super::canvas::Canvas;
use crate::diagnostics::render_profile::{self, Section};

/// Coverage samples are 4 bits wide.
const BITS_PER_SAMPLE: usize = 4;
const SAMPLES_PER_BYTE: usize = u8::BITS as usize / BITS_PER_SAMPLE;
const SAMPLE_MASK: u8 = 0x0F;
/// Scales a 4-bit sample to 8-bit alpha (`15 * 17 == 255`).
const SAMPLE_TO_ALPHA: u8 = OPAQUE / SAMPLE_MASK;

/// Drawn in place of a character a text atlas does not contain.
const REPLACEMENT_CHAR: char = '\u{FFFD}';
/// Drawn in place of a character an atlas without [`REPLACEMENT_CHAR`]
/// (a numeral atlas) does not contain.
const FALLBACK_CHAR: char = '-';

/// One character of an atlas.
#[derive(Debug, Clone, Copy)]
pub struct Glyph {
    pub ch: char,
    /// Distance the pen moves after this glyph.
    pub advance_px: u8,
    pub width_px: u8,
    pub height_px: u8,
    /// Offset of the bitmap's left edge from the pen position.
    pub left_px: i8,
    /// Offset of the bitmap's top row from the baseline (negative is above).
    pub top_px: i16,
    /// Byte offset of this glyph's samples in [`Font::coverage`].
    pub offset: u32,
}

/// One size of one face.
#[derive(Debug)]
pub struct Font {
    /// Height above the baseline the face reserves for its tallest glyphs.
    pub ascent_px: i32,
    /// Depth below the baseline reserved for descenders.
    pub descent_px: i32,
    /// Height of capitals and digits.
    pub cap_height_px: i32,
    /// Glyphs sorted by character.
    pub glyphs: &'static [Glyph],
    /// 4-bit coverage, row by row per glyph, high sample first.
    pub coverage: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/font_atlases.rs"));

/// Horizontal placement of a string relative to its anchor point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

/// Which line of the text sits on the anchor point's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VAlign {
    /// The top of the line box (ascent).
    Top,
    /// Halfway up a capital or digit: optically centred text.
    Middle,
    /// The baseline.
    Baseline,
}

impl Font {
    /// The glyph for `ch`, or a fallback when the atlas lacks it: the
    /// replacement character in a text atlas, a dash in a numeral atlas.
    pub fn glyph(&self, ch: char) -> Option<&Glyph> {
        self.lookup(ch)
            .or_else(|| self.lookup(REPLACEMENT_CHAR))
            .or_else(|| self.lookup(FALLBACK_CHAR))
    }

    fn lookup(&self, ch: char) -> Option<&Glyph> {
        self.glyphs
            .binary_search_by_key(&ch, |glyph| glyph.ch)
            .ok()
            .map(|index| &self.glyphs[index])
    }

    /// Width in pixels `text` advances the pen by.
    pub fn text_width(&self, text: &str) -> u32 {
        text.chars()
            .filter_map(|ch| self.glyph(ch))
            .map(|glyph| glyph.advance_px as u32)
            .sum()
    }

    /// Distance between the baselines of consecutive lines.
    pub const fn line_height(&self) -> u32 {
        (self.ascent_px + self.descent_px) as u32
    }

    /// 8-bit coverage of one sample of `glyph`.
    fn alpha_at(&self, glyph: &Glyph, column: usize, row: usize) -> u8 {
        let sample = row * glyph.width_px as usize + column;
        let byte = self
            .coverage
            .get(glyph.offset as usize + sample / SAMPLES_PER_BYTE)
            .copied()
            .unwrap_or(0);
        let nibble = if sample.is_multiple_of(SAMPLES_PER_BYTE) {
            byte >> BITS_PER_SAMPLE
        } else {
            byte & SAMPLE_MASK
        };
        nibble * SAMPLE_TO_ALPHA
    }

    fn draw_glyph<C: Canvas>(&self, canvas: &mut C, glyph: &Glyph, pen: Point, color: Rgb565) {
        let origin = pen + Point::new(glyph.left_px as i32, glyph.top_px as i32);
        for row in 0..glyph.height_px as usize {
            for column in 0..glyph.width_px as usize {
                let alpha = self.alpha_at(glyph, column, row);
                if alpha != 0 {
                    let point = origin + Point::new(column as i32, row as i32);
                    canvas.blend_pixel(point, color, alpha);
                }
            }
        }
    }

    /// Row of the baseline for text anchored at `anchor_y`.
    const fn baseline_y(&self, anchor_y: i32, align: VAlign) -> i32 {
        match align {
            VAlign::Top => anchor_y + self.ascent_px,
            VAlign::Middle => anchor_y + self.cap_height_px / 2,
            VAlign::Baseline => anchor_y,
        }
    }

    /// Draw `text` at `anchor` and return the width drawn.
    pub fn draw<C: Canvas>(
        &self,
        canvas: &mut C,
        text: &str,
        anchor: Point,
        align: (HAlign, VAlign),
        color: Rgb565,
    ) -> u32 {
        let _section = render_profile::enter(Section::Text);
        let width = self.text_width(text);
        let left = match align.0 {
            HAlign::Left => anchor.x,
            HAlign::Center => anchor.x - width as i32 / 2,
            HAlign::Right => anchor.x - width as i32,
        };
        let mut pen = Point::new(left, self.baseline_y(anchor.y, align.1));
        for glyph in text.chars().filter_map(|ch| self.glyph(ch)) {
            self.draw_glyph(canvas, glyph, pen, color);
            pen.x += glyph.advance_px as i32;
        }
        width
    }
}

/// Centred on the anchor both ways: the common case on a round panel.
pub const CENTERED: (HAlign, VAlign) = (HAlign::Center, VAlign::Middle);
/// Left edge at the anchor, vertically centred on it.
pub const LEFT_MIDDLE: (HAlign, VAlign) = (HAlign::Left, VAlign::Middle);
/// Right edge at the anchor, vertically centred on it.
pub const RIGHT_MIDDLE: (HAlign, VAlign) = (HAlign::Right, VAlign::Middle);

/// The largest of `fonts` (ordered large to small) that fits `text` in
/// `max_width_px`; the smallest when none do.
pub fn fit_font(fonts: &[&'static Font], text: &str, max_width_px: u32) -> Option<&'static Font> {
    fonts
        .iter()
        .copied()
        .find(|font| font.text_width(text) <= max_width_px)
        .or(fonts.last().copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display_profile::DisplayProfile;
    use crate::framebuffer::FrameBuffer;

    const PROFILE: DisplayProfile = DisplayProfile::rectangular(200, 100);
    const WHITE: Rgb565 = Rgb565::WHITE;

    #[test]
    fn glyph_tables_are_sorted_and_in_bounds() {
        for font in [&FIGTREE_MEDIUM_22, &FIGTREE_BOLD_34, &FIGTREE_NUMERALS_124] {
            assert!(font.glyphs.windows(2).all(|pair| pair[0].ch < pair[1].ch));
            for glyph in font.glyphs {
                let samples = glyph.width_px as usize * glyph.height_px as usize;
                let end = glyph.offset as usize + samples.div_ceil(SAMPLES_PER_BYTE);
                assert!(end <= font.coverage.len());
            }
        }
    }

    #[test]
    fn width_is_the_sum_of_advances() {
        let font = &FIGTREE_MEDIUM_22;
        let one = font.text_width("8");
        assert!(one > 0);
        assert_eq!(font.text_width("888"), 3 * one);
        assert_eq!(font.text_width(""), 0);
    }

    #[test]
    fn unknown_characters_fall_back_instead_of_vanishing() {
        let numerals = &FIGTREE_NUMERALS_48;
        assert_eq!(numerals.text_width("x"), numerals.text_width("-"));
    }

    #[test]
    fn text_atlases_draw_a_mark_for_characters_they_lack() {
        let font = &FIGTREE_MEDIUM_22;
        let mark = font.glyph(REPLACEMENT_CHAR).expect("text atlases hold it");
        assert_eq!(font.glyph('é').map(|glyph| glyph.ch), Some(mark.ch));
        assert!(mark.width_px > 0 && mark.height_px > 0, "it is visible");
    }

    #[test]
    fn larger_sizes_are_wider() {
        assert!(FIGTREE_NUMERALS_124.text_width("25.3") > FIGTREE_NUMERALS_88.text_width("25.3"));
    }

    #[test]
    fn fit_picks_the_largest_font_that_fits() {
        let fonts = [
            &FIGTREE_NUMERALS_124,
            &FIGTREE_NUMERALS_88,
            &FIGTREE_NUMERALS_48,
        ];
        let narrow = FIGTREE_NUMERALS_88.text_width("1011.2");
        let chosen = fit_font(&fonts, "1011.2", narrow).expect("list is not empty");
        assert_eq!(chosen.cap_height_px, FIGTREE_NUMERALS_88.cap_height_px);
        let fallback = fit_font(&fonts, "1011.2", 1).expect("list is not empty");
        assert_eq!(fallback.cap_height_px, FIGTREE_NUMERALS_48.cap_height_px);
    }

    #[test]
    fn drawing_stays_inside_the_measured_box_and_is_antialiased() {
        let mut canvas = FrameBuffer::new(&PROFILE);
        let font = &FIGTREE_BOLD_34;
        let anchor = Point::new(100, 50);
        let width = font.draw(&mut canvas, "Baro", anchor, CENTERED, WHITE) as i32;

        let mut partial = 0;
        let mut solid = 0;
        for y in 0..100 {
            for x in 0..200 {
                let pixel = canvas.pixel(Point::new(x, y));
                if pixel == Rgb565::BLACK {
                    continue;
                }
                // One pixel of slack for side bearings.
                assert!((anchor.x - width / 2 - 1..=anchor.x + width / 2 + 1).contains(&x));
                if pixel == WHITE {
                    solid += 1;
                } else {
                    partial += 1;
                }
            }
        }
        assert!(solid > 0);
        assert!(partial > 0, "edges must carry partial coverage");
    }

    #[test]
    fn middle_alignment_centres_capitals_on_the_anchor() {
        let mut canvas = FrameBuffer::new(&PROFILE);
        let font = &FIGTREE_BOLD_34;
        font.draw(&mut canvas, "H", Point::new(100, 50), CENTERED, WHITE);
        let rows: alloc::vec::Vec<i32> = (0..100)
            .filter(|y| (0..200).any(|x| canvas.pixel(Point::new(x, *y)) != Rgb565::BLACK))
            .collect();
        let top = *rows.first().expect("glyph drawn");
        let bottom = *rows.last().expect("glyph drawn");
        assert!(((top + bottom) / 2 - 50).abs() <= 1);
    }
}
