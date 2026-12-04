//! Trend page layout for round panels.
//!
//! Top to bottom, every element is centred and sized from the panel diameter:
//! the title under the top of the bezel (tap there to go back), the current
//! value, the graph in a quality-tinted band across the widest part of the
//! circle, the window statistics, and the quality as a label over a thick
//! gauge arc on the bottom of the bezel, as on the dial.

extern crate alloc;
use alloc::format;
use alloc::string::String;
use core::fmt::Write;

use embedded_graphics::Drawable as EgDrawable;
use embedded_graphics::mono_font::MonoFont;
use embedded_graphics::mono_font::iso_8859_1::FONT_10X20;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};

use crate::ui::WHITE;
use crate::ui::round::RoundFrame;
use crate::ui::scaled::{draw_scaled_text_centered, fit_text_scale, scaled_text_size};
use crate::ui::styling::COLOR_BACKGROUND;

use super::constants::LIGHT_GRAY;
use super::layout::stacked_stat_value;
use super::page::TrendPage;

/// Top and bottom of the graph band, in percent of the diameter.
pub(super) const GRAPH_TOP_PERCENT: u32 = 36;
pub(super) const GRAPH_BOTTOM_PERCENT: u32 = 69;

/// Top of the statistics row, in percent of the diameter. It ends where the
/// content area does.
pub(super) const STATS_TOP_PERCENT: u32 = 71;

/// Quality gauge arc over the bottom of the bezel, centred on 6 o'clock
/// (angles clockwise from 3 o'clock).
const QUALITY_RIM_START_DEG: f32 = 50.0;
const QUALITY_RIM_SWEEP_DEG: f32 = 80.0;

/// Gap between the current value and its unit.
const VALUE_UNIT_GAP_PX: i32 = 4;

/// The current value may use at most this share of the diameter in width.
const VALUE_MAX_WIDTH_PERCENT: u32 = 60;

/// Shown in place of the value before the first reading.
const NO_VALUE_TEXT: &str = "--";

/// Number of statistics columns (avg, min, max).
const STATS_COLUMNS: u32 = 3;

impl TrendPage {
    /// Draw the whole page in the round layout.
    pub(super) fn draw_round<D>(
        &mut self,
        display: &mut D,
        frame: &RoundFrame,
    ) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb565>,
    {
        display.clear(COLOR_BACKGROUND)?;
        let title = self.round_title(frame);
        frame.draw_title(display, &title, true, WHITE)?;
        self.draw_round_value(display, frame)?;
        self.draw_graph_band(display, frame)?;
        self.draw_graph(display)?;
        self.draw_round_stats(display, frame)?;
        self.draw_round_quality(display, frame)
    }

    /// "Humidity - 1h", or the short sensor name when that does not fit the
    /// chord under the top of the bezel.
    fn round_title(&self, frame: &RoundFrame) -> String {
        let full = format!("{} - {}", self.sensor.name(), self.window.label());
        let font = frame.caption_font();
        // The back arrow and its gap take two glyphs beside the title.
        let needed = glyph_advance_px(font) * (full.chars().count() as u32 + 2);
        if needed <= frame.title_room_px() {
            full
        } else {
            format!("{} - {}", self.sensor.short_name(), self.window.label())
        }
    }

    /// Current value, as large as the space above the graph allows, with its
    /// unit beside it.
    fn draw_round_value<D>(&self, display: &mut D, frame: &RoundFrame) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb565>,
    {
        let mut value = String::new();
        match self.data_buffer.points.back() {
            Some((_, stored)) => {
                let shown = self.sensor.display_value_from_stored(*stored);
                let _ = write!(value, "{:.*}", self.sensor.log_precision(), shown);
            }
            None => value.push_str(NO_VALUE_TEXT),
        }

        let top = frame.content_top();
        let bottom = frame.y_at(GRAPH_TOP_PERCENT);
        let font = &FONT_10X20;
        let height_scale = ((bottom - top).max(0) as u32 / font.character_size.height).max(1);
        let max_width = frame.diameter() * VALUE_MAX_WIDTH_PERCENT / 100;
        let scale = fit_text_scale(&value, font, max_width, height_scale);

        let unit = self.sensor.unit();
        let unit_font = frame.detail_font();
        let value_size = scaled_text_size(&value, font, scale);
        let unit_width = glyph_advance_px(unit_font) * unit.chars().count() as u32;
        let total_width = value_size.width as i32 + VALUE_UNIT_GAP_PX + unit_width as i32;
        let left = frame.center().x - total_width / 2;
        let center_y = (top + bottom) / 2;

        let value_center = Point::new(left + value_size.width as i32 / 2, center_y);
        draw_scaled_text_centered(display, &value, value_center, font, scale, WHITE)?;

        // The unit sits on the value's baseline.
        let value_bottom = center_y + value_size.height as i32 / 2;
        let unit_center = Point::new(
            left + value_size.width as i32 + VALUE_UNIT_GAP_PX + unit_width as i32 / 2,
            value_bottom - (unit_font.character_size.height / 2) as i32,
        );
        RoundFrame::draw_centered(display, unit, unit_center, unit_font, LIGHT_GRAY)
    }

    /// Tint a full-width strip behind the graph. The bezel trims its ends,
    /// so the graph reads as a band across the circle.
    fn draw_graph_band<D>(&self, display: &mut D, frame: &RoundFrame) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb565>,
    {
        let strip = frame.strip(
            frame.y_at(GRAPH_TOP_PERCENT),
            frame.y_at(GRAPH_BOTTOM_PERCENT),
        );
        strip
            .into_styled(PrimitiveStyle::with_fill(
                self.current_quality.background_color(),
            ))
            .draw(display)?;
        Ok(())
    }

    /// Avg / min / max, each a label over a value, in columns across the
    /// chord below the graph.
    fn draw_round_stats<D>(&self, display: &mut D, frame: &RoundFrame) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb565>,
    {
        if self.stats.count == 0 {
            return Ok(());
        }
        let band = self.stats_bounds;
        let column_width = band.size.width / STATS_COLUMNS;
        let label_font = frame.detail_font();
        let value_font = frame.caption_font();
        let label_y = band.top_left.y + (label_font.character_size.height / 2) as i32;
        let value_y = label_y
            + ((label_font.character_size.height + value_font.character_size.height) / 2) as i32;

        let stats = [
            ("Avg", self.stats.avg),
            ("Min", self.stats.min),
            ("Max", self.stats.max),
        ];
        for (column, (label, stored)) in stats.into_iter().enumerate() {
            let center_x = column_center_x(band, column_width, column as u32);
            let value = stacked_stat_value(
                self.sensor.display_value_from_stored(stored),
                self.sensor.log_precision(),
                self.sensor.unit(),
                column_width,
                glyph_advance_px(value_font),
            );
            let label_center = Point::new(center_x, label_y);
            RoundFrame::draw_centered(display, label, label_center, label_font, LIGHT_GRAY)?;
            let value_center = Point::new(center_x, value_y);
            RoundFrame::draw_centered(display, &value, value_center, value_font, WHITE)?;
        }
        Ok(())
    }

    /// Quality label in the footer over a gauge arc in the quality colour.
    fn draw_round_quality<D>(&self, display: &mut D, frame: &RoundFrame) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb565>,
    {
        if self.stats.count == 0 {
            return Ok(());
        }
        let color = self.current_quality.foreground_color();
        frame.draw_gauge_rim(display, QUALITY_RIM_START_DEG, QUALITY_RIM_SWEEP_DEG, color)?;
        frame.draw_footer_label(display, self.current_quality.label(), color)
    }
}

/// Horizontal advance of one glyph in `font`.
fn glyph_advance_px(font: &MonoFont<'_>) -> u32 {
    font.character_size.width + font.character_spacing
}

/// Centre of column `column` of `band`, each `column_width` wide.
fn column_center_x(band: Rectangle, column_width: u32, column: u32) -> i32 {
    band.top_left.x + (column * column_width + column_width / 2) as i32
}
