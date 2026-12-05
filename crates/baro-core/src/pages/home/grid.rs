// src/pages/home_grid.rs
//! Home Grid page — a 2×2 grid of sensor cards with mini-graphs.
//!
//! Designed for stationary indoor use. Each card shows the sensor name,
//! current value, quality level, and a small trend sparkline. Tapping
//! a card navigates to its full TrendPage.
//!
//! On round panels the title sits under the top of the bezel, each row of
//! cards is as wide as the chord over it, and the settings gear moves to the
//! bottom cap.

use embedded_graphics::Drawable as EgDrawable;
use embedded_graphics::mono_font::iso_8859_1::{FONT_6X10, FONT_10X20};
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle, RoundedRectangle};
use embedded_graphics::text::{Alignment, Text};

use crate::config::TemperatureUnit;
use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::page::Page;
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::ui::Drawable;
use crate::ui::core::{Action, PageEvent, PageId, SensorData, TouchEvent};
use crate::ui::reading::write_reading;
use crate::ui::round::RoundFrame;
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND, WHITE};

// ---------------------------------------------------------------------------
// Layout constants
// ---------------------------------------------------------------------------

/// Height of the top header bar
const HEADER_HEIGHT_PX: u32 = 36;

/// Corner radius for cards
const CORNER_RADIUS: u32 = 12;

/// Gap between the header and the grid
const GRID_Y_OFFSET: u32 = HEADER_HEIGHT_PX + 4;

/// Horizontal gap between grid cards
const GRID_GAP_X: u32 = 4;

/// Vertical gap between grid cards
const GRID_GAP_Y: u32 = 4;

/// Horizontal padding around the grid
const GRID_PADDING_X: u32 = 4;

/// Pill corner radius for cards
const CARD_CORNER_RADIUS: u32 = 8;

/// Settings gear icon touch target width
const SETTINGS_TOUCH_WIDTH: u32 = 44;

/// Maximum number of sparkline points per card
const SPARKLINE_MAX_POINTS: usize = 30;

/// Height of the sparkline as a share of the card height (40 px on the
/// 98 px cards of a 320x240 panel; taller cards get a taller sparkline)
const SPARKLINE_HEIGHT_PERCENT: u32 = 41;

/// Gap above the card's name line
const CARD_TEXT_TOP_PADDING_PX: i32 = 4;

/// Gap between the name line and the value line
const CARD_LINE_GAP_PX: i32 = 6;

/// Horizontal inset of card text from the card edges
const CARD_TEXT_INSET_X: i32 = 8;

/// Title shown in the header
const PAGE_TITLE: &str = "HOME";

/// Settings affordance (a gear stand-in)
const SETTINGS_GLYPH: &str = "*";

/// Sparkline horizontal padding within card
const SPARKLINE_PADDING_X: u32 = 6;

/// Sparkline bottom margin within card
const SPARKLINE_BOTTOM_MARGIN: u32 = 4;

/// Number of gradient bands below the sparkline
const SPARKLINE_GRADIENT_BANDS: u32 = 4;

/// Header text color (muted)
const COLOR_HEADER_TEXT: Rgb565 = Rgb565::new(20, 40, 20);

/// Muted text for labels
const COLOR_MUTED_TEXT: Rgb565 = Rgb565::new(18, 36, 18);

/// Number of sensors displayed in the grid
const GRID_SENSOR_COUNT: usize = 4;

// ---------------------------------------------------------------------------
// Sensor assignment (same order as HomePage)
// ---------------------------------------------------------------------------

const GRID_SENSORS: [SensorType; GRID_SENSOR_COUNT] = [
    SensorType::Temperature,
    SensorType::Humidity,
    SensorType::Co2,
    SensorType::Lux,
];

// ---------------------------------------------------------------------------
// SensorCard
// ---------------------------------------------------------------------------

/// Fonts used inside a card.
#[derive(Clone, Copy)]
struct CardFonts {
    /// Sensor name, quality and unit
    label: &'static MonoFont<'static>,
    /// Current value
    value: &'static MonoFont<'static>,
}

impl CardFonts {
    const REGULAR: Self = Self {
        label: &FONT_6X10,
        value: &FONT_6X10,
    };

    /// Large round panels have room for bigger card text.
    fn for_round(frame: &RoundFrame) -> Self {
        if frame.is_large() {
            Self {
                label: frame.detail_font(),
                value: &FONT_10X20,
            }
        } else {
            Self::REGULAR
        }
    }
}

/// A single card in the 2×2 grid showing sensor data and a sparkline.
struct SensorCard {
    sensor: SensorType,
    quality: QualityLevel,
    latest_value: Option<f32>,
    /// Ring buffer of recent values for sparkline rendering
    sparkline: [Option<f32>; SPARKLINE_MAX_POINTS],
    sparkline_count: usize,
    sparkline_head: usize,
    dirty: bool,
}

impl SensorCard {
    fn new(sensor: SensorType) -> Self {
        Self {
            sensor,
            quality: QualityLevel::Good,
            latest_value: None,
            sparkline: [None; SPARKLINE_MAX_POINTS],
            sparkline_count: 0,
            sparkline_head: 0,
            dirty: true,
        }
    }

    /// Record the latest reading; `None` means the sensor is missing.
    fn update_value(&mut self, value: Option<f32>) {
        let new_quality = value.map_or(self.quality, |v| QualityLevel::assess(self.sensor, v));
        if new_quality != self.quality || self.latest_value != value {
            self.dirty = true;
        }
        self.quality = new_quality;
        self.latest_value = value;

        // Push into sparkline ring buffer; missing readings are skipped when drawn.
        self.sparkline[self.sparkline_head] = value;
        self.sparkline_head = (self.sparkline_head + 1) % SPARKLINE_MAX_POINTS;
        if self.sparkline_count < SPARKLINE_MAX_POINTS {
            self.sparkline_count += 1;
        }
    }

    /// Map this sensor to its TrendPage PageId
    fn trend_page_id(&self) -> PageId {
        match self.sensor {
            SensorType::Temperature => PageId::TrendTemperature,
            SensorType::Humidity => PageId::TrendHumidity,
            SensorType::Co2 => PageId::TrendCo2,
            SensorType::Lux => PageId::TrendLux,
            SensorType::Pressure => PageId::TrendPressure,
        }
    }

    /// Draw the card at the given bounds
    fn draw<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        bounds: Rectangle,
        temperature_unit: TemperatureUnit,
        fonts: CardFonts,
    ) -> Result<(), D::Error> {
        // Card background with quality-tinted color
        RoundedRectangle::with_equal_corners(
            bounds,
            Size::new(CARD_CORNER_RADIUS, CARD_CORNER_RADIUS),
        )
        .into_styled(PrimitiveStyle::with_fill(COLOR_FOREGROUND))
        .draw(display)?;

        let left_x = bounds.top_left.x + CARD_TEXT_INSET_X;
        let right_x = bounds.top_left.x + bounds.size.width as i32 - CARD_TEXT_INSET_X;

        // Sensor name (top-left)
        let name_y =
            bounds.top_left.y + CARD_TEXT_TOP_PADDING_PX + fonts.label.character_size.height as i32;
        Text::with_alignment(
            self.sensor.short_name(),
            Point::new(left_x, name_y),
            MonoTextStyle::new(fonts.label, COLOR_MUTED_TEXT),
            Alignment::Left,
        )
        .draw(display)?;

        // Quality label (top-right); a missing reading has no quality.
        if self.latest_value.is_some() {
            Text::with_alignment(
                self.quality.short_label(),
                Point::new(right_x, name_y),
                MonoTextStyle::new(fonts.label, self.quality.foreground_color()),
                Alignment::Right,
            )
            .draw(display)?;
        }

        // Current value (large, centered below name), or the missing placeholder.
        // Convert temperature to user's preferred unit; other sensors pass through.
        let (display_val, unit_str) = if self.sensor == SensorType::Temperature {
            (
                self.latest_value.map(|val| temperature_unit.convert(val)),
                temperature_unit.unit_label(),
            )
        } else {
            (self.latest_value, self.sensor.unit())
        };

        let mut buf = heapless::String::<16>::new();
        let _ = write_reading(&mut buf, display_val, self.sensor.log_precision());

        let val_y = name_y + CARD_LINE_GAP_PX + fonts.value.character_size.height as i32;
        Text::with_alignment(
            &buf,
            Point::new(left_x, val_y),
            MonoTextStyle::new(fonts.value, WHITE),
            Alignment::Left,
        )
        .draw(display)?;

        // Unit
        Text::with_alignment(
            unit_str,
            Point::new(right_x, val_y),
            MonoTextStyle::new(fonts.label, COLOR_MUTED_TEXT),
            Alignment::Right,
        )
        .draw(display)?;

        // Sparkline
        self.draw_sparkline(display, bounds)?;

        Ok(())
    }

    /// Draw a sparkline with gradient fill at the bottom of the card.
    fn draw_sparkline<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        card_bounds: Rectangle,
    ) -> Result<(), D::Error> {
        let sparkline_height = card_bounds.size.height * SPARKLINE_HEIGHT_PERCENT / 100;
        if self.sparkline_count < 2 {
            // Show placeholder when insufficient data for a graph
            let placeholder_y = card_bounds.top_left.y + card_bounds.size.height as i32
                - SPARKLINE_BOTTOM_MARGIN as i32
                - (sparkline_height / 2) as i32;
            Text::with_alignment(
                "Collecting data...",
                Point::new(
                    card_bounds.top_left.x + (card_bounds.size.width / 2) as i32,
                    placeholder_y,
                ),
                MonoTextStyle::new(&FONT_6X10, COLOR_MUTED_TEXT),
                Alignment::Center,
            )
            .draw(display)?;
            return Ok(());
        }

        let spark_x = card_bounds.top_left.x + SPARKLINE_PADDING_X as i32;
        let spark_width = card_bounds
            .size
            .width
            .saturating_sub(SPARKLINE_PADDING_X * 2) as i32;
        let spark_y_bottom = card_bounds.top_left.y + card_bounds.size.height as i32
            - SPARKLINE_BOTTOM_MARGIN as i32;

        // Collect valid values in order (oldest first)
        let mut values: heapless::Vec<f32, SPARKLINE_MAX_POINTS> = heapless::Vec::new();
        for i in 0..self.sparkline_count {
            let idx = if self.sparkline_count < SPARKLINE_MAX_POINTS {
                i
            } else {
                (self.sparkline_head + i) % SPARKLINE_MAX_POINTS
            };
            if let Some(v) = self.sparkline[idx] {
                let _ = values.push(v);
            }
        }

        if values.len() < 2 {
            return Ok(());
        }

        // Find min/max for scaling
        let mut min_val = values[0];
        let mut max_val = values[0];
        for &v in &values {
            if v < min_val {
                min_val = v;
            }
            if v > max_val {
                max_val = v;
            }
        }

        let range = max_val - min_val;
        let range = if range < 0.001 { 1.0 } else { range };

        let line_color = self.quality.foreground_color();
        let bg_color = COLOR_FOREGROUND; // card background

        // Pre-compute gradient band colors (line_color → bg_color)
        let line_r = ((line_color.into_storage() >> 11) & 0x1F) as u32;
        let line_g = ((line_color.into_storage() >> 5) & 0x3F) as u32;
        let line_b = (line_color.into_storage() & 0x1F) as u32;
        let bg_r = ((bg_color.into_storage() >> 11) & 0x1F) as u32;
        let bg_g = ((bg_color.into_storage() >> 5) & 0x3F) as u32;
        let bg_b = (bg_color.into_storage() & 0x1F) as u32;

        // Draw gradient fill below the line, column by column
        let point_count = values.len();
        for px in 0..spark_width {
            // Interpolate the Y value at this x position
            let frac = px as f32 / (spark_width - 1).max(1) as f32;
            let data_pos = frac * (point_count - 1) as f32;
            let idx_left = (data_pos as usize).min(point_count - 2);
            let t = data_pos - idx_left as f32;
            let val = values[idx_left] * (1.0 - t) + values[idx_left + 1] * t;

            let line_y =
                spark_y_bottom - ((val - min_val) / range * sparkline_height as f32) as i32;
            let fill_height = (spark_y_bottom - line_y).max(0);

            if fill_height <= 0 {
                continue;
            }

            let x = spark_x + px;
            let bands = SPARKLINE_GRADIENT_BANDS.min(fill_height as u32).max(1);
            let band_h = fill_height as u32 / bands;

            for band in 0..bands {
                // t_band: 0 at line → 1 at bottom
                let t_band = (band * 256) / bands;
                let r = (line_r as i32 + (bg_r as i32 - line_r as i32) * t_band as i32 / 256)
                    .clamp(0, 31) as u32;
                let g = (line_g as i32 + (bg_g as i32 - line_g as i32) * t_band as i32 / 256)
                    .clamp(0, 63) as u32;
                let b = (line_b as i32 + (bg_b as i32 - line_b as i32) * t_band as i32 / 256)
                    .clamp(0, 31) as u32;
                let color = Rgb565::new(r as u8, g as u8, b as u8);

                let by = line_y + (band * band_h) as i32;
                let bh = if band == bands - 1 {
                    (spark_y_bottom - by) as u32
                } else {
                    band_h
                };

                Rectangle::new(Point::new(x, by), Size::new(1, bh))
                    .into_styled(PrimitiveStyle::with_fill(color))
                    .draw(display)?;
            }
        }

        // Draw line segments on top of gradient
        for i in 0..(point_count - 1) {
            let x1 = spark_x + (i as i32 * spark_width) / (point_count as i32 - 1);
            let x2 = spark_x + ((i + 1) as i32 * spark_width) / (point_count as i32 - 1);

            let y1 =
                spark_y_bottom - ((values[i] - min_val) / range * sparkline_height as f32) as i32;
            let y2 = spark_y_bottom
                - ((values[i + 1] - min_val) / range * sparkline_height as f32) as i32;

            draw_line(display, x1, y1, x2, y2, line_color)?;
        }

        Ok(())
    }
}

/// Draw a 1px line between two points using incremental steps.
fn draw_line<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: Rgb565,
) -> Result<(), D::Error> {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;

    let mut cx = x0;
    let mut cy = y0;

    let style = PrimitiveStyle::with_fill(color);

    loop {
        Rectangle::new(Point::new(cx, cy), Size::new(1, 1))
            .into_styled(style)
            .draw(display)?;

        if cx == x1 && cy == y1 {
            break;
        }

        let e2 = 2 * err;
        if e2 >= dy {
            if cx == x1 {
                break;
            }
            err += dy;
            cx += sx;
        }
        if e2 <= dx {
            if cy == y1 {
                break;
            }
            err += dx;
            cy += sy;
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// HomeGridPage
// ---------------------------------------------------------------------------

/// Home Grid page showing a 2×2 grid of sensor cards with mini sparklines.
pub struct HomeGridPage {
    bounds: Rectangle,
    /// Set on round panels, which use the centred, chord-aware layout.
    round: Option<RoundFrame>,
    cards: [SensorCard; GRID_SENSOR_COUNT],
    settings_touch_bounds: Rectangle,
    /// Current temperature display unit (updated via `ConfigChanged` events).
    temperature_unit: TemperatureUnit,
    dirty: bool,
}

impl HomeGridPage {
    /// Create the page for the panel described by `profile`.
    pub fn new(profile: DisplayProfile) -> Self {
        let bounds = profile.bounds();
        let round = RoundFrame::new(profile);
        let cards = [
            SensorCard::new(GRID_SENSORS[0]),
            SensorCard::new(GRID_SENSORS[1]),
            SensorCard::new(GRID_SENSORS[2]),
            SensorCard::new(GRID_SENSORS[3]),
        ];

        let settings_touch_bounds = match round {
            Some(frame) => frame.footer_zone(),
            None => Rectangle::new(
                Point::new(
                    bounds.top_left.x + bounds.size.width as i32 - SETTINGS_TOUCH_WIDTH as i32,
                    bounds.top_left.y,
                ),
                Size::new(SETTINGS_TOUCH_WIDTH, HEADER_HEIGHT_PX),
            ),
        };

        Self {
            bounds,
            round,
            cards,
            settings_touch_bounds,
            temperature_unit: TemperatureUnit::default(),
            dirty: true,
        }
    }

    /// Initialize the page from the centralized sensor data store.
    ///
    /// Restores latest sensor values and sparkline ring buffers so the page
    /// does not start blank after a navigation round-trip.
    pub fn load_from_store(&mut self, store: &SensorDataStore) {
        // Restore latest values
        if let Some(data) = store.latest() {
            self.update_cards(data);
        }

        // Restore sparkline ring buffers
        for (i, card) in self.cards.iter_mut().enumerate() {
            let (buf, count, head) = store.sparkline(i);
            card.sparkline = *buf;
            card.sparkline_count = count;
            card.sparkline_head = head;
        }

        self.dirty = true;
    }

    /// Give every card its reading from `data`, missing ones included.
    fn update_cards(&mut self, data: &SensorData) {
        for card in &mut self.cards {
            card.update_value(card.sensor.value_from(data));
        }
    }

    /// Calculate the bounding rectangle for a card at grid position (row, col).
    fn card_bounds(&self, row: usize, col: usize) -> Rectangle {
        if let Some(frame) = self.round {
            return Self::round_card_bounds(&frame, row, col);
        }
        let available_width = self
            .bounds
            .size
            .width
            .saturating_sub(GRID_PADDING_X * 2 + GRID_GAP_X);
        let card_width = available_width / 2;

        let available_height = self
            .bounds
            .size
            .height
            .saturating_sub(GRID_Y_OFFSET + GRID_GAP_Y);
        let card_height = available_height / 2;

        let x = self.bounds.top_left.x
            + GRID_PADDING_X as i32
            + (col as u32 * (card_width + GRID_GAP_X)) as i32;
        let y = self.bounds.top_left.y
            + GRID_Y_OFFSET as i32
            + (row as u32 * (card_height + GRID_GAP_Y)) as i32;

        Rectangle::new(Point::new(x, y), Size::new(card_width, card_height))
    }

    /// Card at (row, col) on a round panel: the rows split the content area,
    /// and each row is as wide as the chord over it.
    fn round_card_bounds(frame: &RoundFrame, row: usize, col: usize) -> Rectangle {
        let top = frame.content_top();
        let height = (frame.content_bottom() - top) as u32;
        let card_height = height.saturating_sub(GRID_GAP_Y) / 2;
        let row_top = top + (row as u32 * (card_height + GRID_GAP_Y)) as i32;
        let row_band = frame.band(row_top, card_height);
        let card_width = row_band.size.width.saturating_sub(GRID_GAP_X) / 2;
        let x = row_band.top_left.x + (col as u32 * (card_width + GRID_GAP_X)) as i32;
        Rectangle::new(Point::new(x, row_top), Size::new(card_width, card_height))
    }

    fn card_fonts(&self) -> CardFonts {
        self.round
            .map_or(CardFonts::REGULAR, |frame| CardFonts::for_round(&frame))
    }

    /// Map a flat card index (0–3) to (row, col)
    fn card_grid_position(index: usize) -> (usize, usize) {
        (index / 2, index % 2)
    }

    fn draw_header<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        let header_rect = Rectangle::new(
            self.bounds.top_left,
            Size::new(self.bounds.size.width, HEADER_HEIGHT_PX),
        );

        RoundedRectangle::with_equal_corners(header_rect, Size::new(CORNER_RADIUS, CORNER_RADIUS))
            .into_styled(PrimitiveStyle::with_fill(COLOR_FOREGROUND))
            .draw(display)?;

        // Grid icon (4 small squares)
        let grid_x = self.bounds.top_left.x + 12;
        let grid_y = self.bounds.top_left.y + 10;
        let sq = 6u32;
        let gap: i32 = 2;
        let sq_style = PrimitiveStyle::with_fill(COLOR_HEADER_TEXT);

        for row in 0..2 {
            for col in 0..2 {
                Rectangle::new(
                    Point::new(
                        grid_x + col * (sq as i32 + gap),
                        grid_y + row * (sq as i32 + gap),
                    ),
                    Size::new(sq, sq),
                )
                .into_styled(sq_style)
                .draw(display)?;
            }
        }

        // Title
        Text::with_alignment(
            PAGE_TITLE,
            Point::new(
                self.bounds.top_left.x + 36,
                self.bounds.top_left.y + (HEADER_HEIGHT_PX / 2 + 4) as i32,
            ),
            MonoTextStyle::new(&FONT_6X10, COLOR_HEADER_TEXT),
            Alignment::Left,
        )
        .draw(display)?;

        // Settings gear icon (right side)
        let gear_x = self.bounds.top_left.x + self.bounds.size.width as i32 - 24;
        let gear_y = self.bounds.top_left.y + (HEADER_HEIGHT_PX / 2 + 4) as i32;
        Text::with_alignment(
            SETTINGS_GLYPH,
            Point::new(gear_x, gear_y),
            MonoTextStyle::new(&FONT_10X20, COLOR_HEADER_TEXT),
            Alignment::Center,
        )
        .draw(display)?;

        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Page trait
// ---------------------------------------------------------------------------

impl Page for HomeGridPage {
    fn id(&self) -> PageId {
        PageId::HomeGrid
    }

    fn title(&self) -> &str {
        "Home Grid"
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        if let TouchEvent::Press(point) = event {
            let pt = point.to_point();

            // Settings gear
            if self.settings_touch_bounds.contains(pt) {
                return Some(Action::NavigateToPage(PageId::Settings));
            }

            // Check each card
            for i in 0..GRID_SENSOR_COUNT {
                let (row, col) = Self::card_grid_position(i);
                let card_rect = self.card_bounds(row, col);
                if card_rect.contains(pt) {
                    return Some(Action::NavigateToPage(self.cards[i].trend_page_id()));
                }
            }
        }
        None
    }

    fn update(&mut self) {}

    fn on_event(&mut self, event: &PageEvent) -> bool {
        match event {
            PageEvent::SensorUpdate(data) => {
                self.update_cards(data);
                self.dirty = true;
                true
            }
            PageEvent::ConfigChanged(config) => {
                if self.temperature_unit != config.temperature_unit {
                    self.temperature_unit = config.temperature_unit;
                    self.dirty = true;
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn draw_page<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
    ) -> Result<(), D::Error> {
        Drawable::draw(self, display)
    }

    fn bounds(&self) -> Rectangle {
        Drawable::bounds(self)
    }

    fn is_dirty(&self) -> bool {
        Drawable::is_dirty(self)
    }

    fn mark_clean(&mut self) {
        Drawable::mark_clean(self)
    }

    fn mark_dirty(&mut self) {
        Drawable::mark_dirty(self)
    }
}

// ---------------------------------------------------------------------------
// Drawable
// ---------------------------------------------------------------------------

impl Drawable for HomeGridPage {
    fn draw<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        if !self.dirty {
            return Ok(());
        }

        match self.round {
            Some(frame) => {
                frame.draw_background(display)?;
                frame.draw_title(display, PAGE_TITLE, false, COLOR_HEADER_TEXT)?;
                frame.draw_footer_label(display, SETTINGS_GLYPH, COLOR_HEADER_TEXT)?;
            }
            None => {
                display.clear(COLOR_BACKGROUND)?;
                self.draw_header(display)?;
            }
        }

        // Draw 2×2 grid of sensor cards
        let fonts = self.card_fonts();
        for i in 0..GRID_SENSOR_COUNT {
            let (row, col) = Self::card_grid_position(i);
            let card_rect = self.card_bounds(row, col);
            self.cards[i].draw(display, card_rect, self.temperature_unit, fonts)?;
        }

        Ok(())
    }

    fn bounds(&self) -> Rectangle {
        self.bounds
    }

    fn is_dirty(&self) -> bool {
        self.dirty || self.cards.iter().any(|c| c.dirty)
    }

    fn mark_clean(&mut self) {
        self.dirty = false;
        for card in &mut self.cards {
            card.dirty = false;
        }
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
        for card in &mut self.cards {
            card.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading_with_co2(co2: Option<f32>) -> PageEvent {
        PageEvent::SensorUpdate(SensorData {
            temperature: Some(21.0),
            humidity: Some(45.0),
            co2,
            lux: Some(300.0),
            pressure: Some(1013.0),
            timestamp: 0,
        })
    }

    fn co2_card(page: &HomeGridPage) -> &SensorCard {
        page.cards
            .iter()
            .find(|card| card.sensor == SensorType::Co2)
            .expect("the grid shows CO2")
    }

    #[test]
    fn a_missing_reading_clears_the_card_and_a_recovered_one_restores_it() {
        let mut page = HomeGridPage::new(DisplayProfile::rectangular(320, 240));
        page.on_event(&reading_with_co2(Some(600.0)));
        assert_eq!(co2_card(&page).latest_value, Some(600.0));

        page.on_event(&reading_with_co2(None));
        assert_eq!(co2_card(&page).latest_value, None);

        page.on_event(&reading_with_co2(Some(650.0)));
        assert_eq!(co2_card(&page).latest_value, Some(650.0));
    }
}
