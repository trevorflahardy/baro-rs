// src/pages/monitor.rs
//! Monitor page with live sensor data and log feed.
//!
//! Displays a header with back navigation, current sensor values,
//! and a scrolling log of raw samples and rollup events.
//!
//! On round panels the title sits under the top of the bezel, the live values
//! are centred lines and the log runs unboxed below them, each line as wide as
//! the chord at its height.

use core::fmt::Write;

use embedded_graphics::Drawable as EgDrawable;
use embedded_graphics::mono_font::iso_8859_1::FONT_6X10;
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{
    PrimitiveStyle, PrimitiveStyleBuilder, Rectangle, RoundedRectangle,
};
use embedded_graphics::text::{Alignment, Baseline, Text};
use heapless::{String as HeaplessString, Vec};

use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::page::Page;
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::ui::Drawable;
use crate::ui::core::{Action, PageEvent, PageId, SensorData, StorageEvent, TouchEvent};
use crate::ui::reading::write_reading;
use crate::ui::round::RoundFrame;
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND, FONT_6X10_CHAR_WIDTH_PX, WHITE};

// ---------------------------------------------------------------------------
// Layout constants
// ---------------------------------------------------------------------------

/// Height of the header bar
const HEADER_HEIGHT_PX: u32 = 36;

/// Corner radius for header
const CORNER_RADIUS: u32 = 12;

/// Back button touch target width
const BACK_TOUCH_WIDTH: u32 = 44;

/// Y offset for sensor section
const SENSOR_SECTION_Y: u32 = HEADER_HEIGHT_PX + 4;

/// Number of columns in the live sensor grid.
const SENSOR_COLUMNS: usize = 2;

/// Vertical spacing between sensor rows, in pixels.
const SENSOR_ROW_HEIGHT_PX: i32 = 16;

/// Y offset of the first sensor row relative to the section top.
const SENSOR_ROW_BASELINE_Y: i32 = 12;

/// Extra pixels below the last sensor row (separator + padding).
const SENSOR_SECTION_TRAILING_PX: u32 = 6;

/// Height of the sensor values section, sized to fit every supported sensor.
const SENSOR_ROW_COUNT: usize = SensorType::ALL.len().div_ceil(SENSOR_COLUMNS);
const SENSOR_SECTION_HEIGHT: u32 = SENSOR_ROW_BASELINE_Y as u32
    + SENSOR_ROW_COUNT as u32 * SENSOR_ROW_HEIGHT_PX as u32
    + SENSOR_SECTION_TRAILING_PX;

/// Y offset for the log feed area
const LOG_Y_OFFSET: u32 = SENSOR_SECTION_Y + SENSOR_SECTION_HEIGHT + 4;

/// Log feed border stroke width
const LOG_BORDER_WIDTH: u32 = 1;

/// Log text left padding
const LOG_TEXT_PADDING_LEFT: i32 = 4;

/// Log line height
const LOG_LINE_HEIGHT: i32 = 12;

/// Horizontal padding
const PADDING_X: u32 = 6;

/// Maximum log entries
const MAX_LOG_ENTRIES: usize = 20;

/// Maximum characters retained per log entry. Must be large enough to hold a
/// summary line with every sensor in [`SensorType::ALL`].
const LOG_ENTRY_CAPACITY: usize = 96;

/// Maximum characters in one `Name:ValueUnit` segment (e.g. `"Pres:1013.2hPa"`).
const LOG_SEGMENT_CAPACITY: usize = 24;

/// Pixels of horizontal space reserved between adjacent sensor segments.
const LOG_SEGMENT_GAP_PX: i32 = FONT_6X10_CHAR_WIDTH_PX as i32;

/// Header text color (muted)
const COLOR_HEADER_TEXT: Rgb565 = Rgb565::new(20, 40, 20);

/// Muted text color
const COLOR_MUTED_TEXT: Rgb565 = Rgb565::new(18, 36, 18);

/// Title shown in the header
const PAGE_TITLE: &str = "MONITOR";

/// Extra spacing between lines on round panels, on top of the font height
const ROUND_LINE_SPACING_PX: u32 = 3;

/// Width of the separator between live values and log on round panels, in
/// percent of the diameter
const ROUND_SEPARATOR_WIDTH_PERCENT: u32 = 40;

/// Horizontal span `(left_x, right_limit)` available to a log line at a
/// baseline y.
type LineSpan<'a> = &'a dyn Fn(i32) -> (i32, i32);

// ---------------------------------------------------------------------------
// LogEntry
// ---------------------------------------------------------------------------

/// One item in the scrolling monitor log.
///
/// `Sensor` entries are rendered as wrapping, color-coded segments at draw
/// time so their appearance stays in sync with current quality thresholds.
/// `Text` entries are plain single-line messages (raw samples, rollups).
#[derive(Clone)]
enum LogEntry {
    Sensor(SensorData),
    Text(HeaplessString<LOG_ENTRY_CAPACITY>),
}

// ---------------------------------------------------------------------------
// MonitorPage
// ---------------------------------------------------------------------------

pub struct MonitorPage {
    bounds: Rectangle,
    /// Set on round panels, which use the centred, chord-aware layout.
    round: Option<RoundFrame>,
    log_entries: Vec<LogEntry, MAX_LOG_ENTRIES>,
    /// Latest value per sensor, indexed by position in [`SensorType::ALL`].
    last_values: [Option<f32>; SensorType::ALL.len()],
    dirty: bool,
}

impl MonitorPage {
    /// Create the page for the panel described by `profile`.
    pub fn new(profile: DisplayProfile) -> Self {
        Self {
            bounds: profile.bounds(),
            round: RoundFrame::new(profile),
            log_entries: Vec::new(),
            last_values: [None; SensorType::ALL.len()],
            dirty: true,
        }
    }

    /// Kept for API compatibility.
    pub fn init(&mut self) {
        self.dirty = true;
    }

    /// Initialize sensor values from the centralized data store so the
    /// page shows current readings immediately instead of starting blank.
    pub fn load_from_store(&mut self, store: &SensorDataStore) {
        if let Some(data) = store.latest() {
            self.ingest_sensor_data(data);
            self.dirty = true;
        }
    }

    /// Copy every reading in `data` into [`Self::last_values`]; a missing
    /// reading replaces the previous value with `None`.
    fn ingest_sensor_data(&mut self, data: &SensorData) {
        for (slot, sensor) in self.last_values.iter_mut().zip(SensorType::ALL.iter()) {
            *slot = sensor.value_from(data);
        }
    }

    /// Format a single sensor reading as an ASCII-safe log segment such as
    /// `"Temp:21.3C"`, or `"Temp:--"` when it is missing. Returned buffer is
    /// at most [`LOG_SEGMENT_CAPACITY`] characters — enough for any supported
    /// sensor's short name + value.
    fn format_sensor_segment(
        sensor: SensorType,
        value: Option<f32>,
    ) -> HeaplessString<LOG_SEGMENT_CAPACITY> {
        let mut buf = HeaplessString::<LOG_SEGMENT_CAPACITY>::new();
        let _ = write!(buf, "{}:", sensor.short_name());
        Self::write_value_with_unit(&mut buf, sensor, value);
        buf
    }

    /// Append `value` and its unit, or only the missing placeholder.
    fn write_value_with_unit<W: Write>(out: &mut W, sensor: SensorType, value: Option<f32>) {
        let _ = write_reading(out, value, sensor.log_precision());
        if value.is_some() {
            let _ = out.write_str(sensor.unit());
        }
    }

    fn back_touch_bounds(&self) -> Rectangle {
        match self.round {
            Some(frame) => frame.header_zone(),
            None => Rectangle::new(
                self.bounds.top_left,
                Size::new(BACK_TOUCH_WIDTH, HEADER_HEIGHT_PX),
            ),
        }
    }

    /// Format the live value of the sensor at `index` in [`SensorType::ALL`].
    fn live_value_text(&self, index: usize, sensor: SensorType) -> HeaplessString<32> {
        let mut buf = HeaplessString::<32>::new();
        let _ = write!(buf, "{}: ", sensor.short_name());
        Self::write_value_with_unit(&mut buf, sensor, self.last_values[index]);
        buf
    }

    fn push_log_entry(&mut self, entry: LogEntry) {
        if self.log_entries.len() >= MAX_LOG_ENTRIES {
            for i in 0..(MAX_LOG_ENTRIES - 1) {
                let next = self.log_entries.get(i + 1).cloned();
                if let (Some(dst), Some(next)) = (self.log_entries.get_mut(i), next) {
                    *dst = next;
                }
            }
            if let Some(last) = self.log_entries.get_mut(MAX_LOG_ENTRIES - 1) {
                *last = entry;
            }
        } else {
            self.log_entries.push(entry).ok();
        }
    }

    fn add_text_entry(&mut self, message: &str) {
        let mut buf = HeaplessString::<LOG_ENTRY_CAPACITY>::new();
        buf.push_str(message).ok();
        self.push_log_entry(LogEntry::Text(buf));
    }

    fn log_area_bounds(&self) -> Rectangle {
        let x = self.bounds.top_left.x + PADDING_X as i32;
        let y = self.bounds.top_left.y + LOG_Y_OFFSET as i32;
        let width = self.bounds.size.width.saturating_sub(PADDING_X * 2);
        let height = self.bounds.size.height.saturating_sub(LOG_Y_OFFSET + 2);
        Rectangle::new(Point::new(x, y), Size::new(width, height))
    }

    fn draw_header<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        let header_rect = Rectangle::new(
            self.bounds.top_left,
            Size::new(self.bounds.size.width, HEADER_HEIGHT_PX),
        );

        RoundedRectangle::with_equal_corners(header_rect, Size::new(CORNER_RADIUS, CORNER_RADIUS))
            .into_styled(PrimitiveStyle::with_fill(COLOR_FOREGROUND))
            .draw(display)?;

        let text_y = self.bounds.top_left.y + (HEADER_HEIGHT_PX / 2 + 4) as i32;

        // Back arrow
        Text::with_alignment(
            "<",
            Point::new(self.bounds.top_left.x + 12, text_y),
            MonoTextStyle::new(&FONT_6X10, COLOR_HEADER_TEXT),
            Alignment::Left,
        )
        .draw(display)?;

        // Title
        Text::with_alignment(
            PAGE_TITLE,
            Point::new(self.bounds.top_left.x + 28, text_y),
            MonoTextStyle::new(&FONT_6X10, COLOR_HEADER_TEXT),
            Alignment::Left,
        )
        .draw(display)?;

        Ok(())
    }

    fn draw_sensor_values<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
    ) -> Result<(), D::Error> {
        let x = self.bounds.top_left.x + PADDING_X as i32;
        let y_base = self.bounds.top_left.y + SENSOR_SECTION_Y as i32;
        let text_style = MonoTextStyle::new(&FONT_6X10, WHITE);

        let usable_width = self.bounds.size.width.saturating_sub(PADDING_X * 2);
        let column_width = (usable_width / SENSOR_COLUMNS as u32) as i32;

        for (idx, sensor) in SensorType::ALL.iter().enumerate() {
            let col = (idx % SENSOR_COLUMNS) as i32;
            let row = (idx / SENSOR_COLUMNS) as i32;
            let cell_x = x + col * column_width;
            let cell_y = y_base + SENSOR_ROW_BASELINE_Y + row * SENSOR_ROW_HEIGHT_PX;
            let text = self.live_value_text(idx, *sensor);
            Text::new(&text, Point::new(cell_x, cell_y), text_style).draw(display)?;
        }

        // Separator line
        let sep_y = y_base + SENSOR_SECTION_HEIGHT as i32 - 2;
        Rectangle::new(Point::new(x, sep_y), Size::new(usable_width, 1))
            .into_styled(PrimitiveStyle::with_fill(COLOR_MUTED_TEXT))
            .draw(display)?;

        Ok(())
    }

    fn draw_log_feed<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
    ) -> Result<(), D::Error> {
        let log_area = self.log_area_bounds();

        // Log area background with border
        let style = PrimitiveStyleBuilder::new()
            .fill_color(COLOR_BACKGROUND)
            .stroke_color(COLOR_MUTED_TEXT)
            .stroke_width(LOG_BORDER_WIDTH)
            .build();
        log_area.into_styled(style).draw(display)?;

        let left_x = log_area.top_left.x + LOG_TEXT_PADDING_LEFT;
        let right_limit = log_area.top_left.x + log_area.size.width as i32 - LOG_TEXT_PADDING_LEFT;
        let lines = LogLines {
            font: &FONT_6X10,
            line_height: LOG_LINE_HEIGHT,
            first_baseline: log_area.top_left.y + LOG_LINE_HEIGHT,
            max_baseline: log_area.top_left.y + log_area.size.height as i32 - 2,
        };
        self.draw_log_lines(display, &lines, &|_| (left_x, right_limit))
    }

    /// Draw log entries, newest first, until the area is full.
    fn draw_log_lines<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        lines: &LogLines,
        span_at: LineSpan<'_>,
    ) -> Result<(), D::Error> {
        let mut y = lines.first_baseline;
        for entry in self.log_entries.iter().rev() {
            if y > lines.max_baseline {
                break;
            }
            match entry {
                LogEntry::Text(message) => {
                    let (left_x, _) = span_at(y);
                    Text::new(
                        message.as_str(),
                        Point::new(left_x, y),
                        MonoTextStyle::new(lines.font, WHITE),
                    )
                    .draw(display)?;
                    y += lines.line_height;
                }
                LogEntry::Sensor(data) => {
                    y = Self::draw_sensor_log_entry(display, data, lines, span_at, y)?;
                }
            }
        }
        Ok(())
    }

    /// Render a sensor log entry, colour-coding each sensor's short name by
    /// its current quality rating and wrapping segments to additional lines
    /// when they would overflow the log area. Returns the next free y.
    fn draw_sensor_log_entry<D: DrawTarget<Color = Rgb565>>(
        display: &mut D,
        data: &SensorData,
        lines: &LogLines,
        span_at: LineSpan<'_>,
        start_y: i32,
    ) -> Result<i32, D::Error> {
        let mut y = start_y;
        let (mut left_x, mut right_limit) = span_at(y);
        let mut x = left_x;
        let mut first_on_line = true;
        let char_w = glyph_advance_px(lines.font);
        let font = lines.font;

        for sensor in SensorType::ALL {
            let value = sensor.value_from(data);
            let segment = Self::format_sensor_segment(*sensor, value);
            let segment_width = segment.chars().count() as i32 * char_w;
            let gap = if first_on_line { 0 } else { LOG_SEGMENT_GAP_PX };

            if !first_on_line && x + gap + segment_width > right_limit {
                y += lines.line_height;
                if y > lines.max_baseline {
                    return Ok(y);
                }
                (left_x, right_limit) = span_at(y);
                x = left_x;
            } else {
                x += gap;
            }

            let name_width = sensor.short_name().len() as i32 * char_w;
            let quality_color = value.map_or(COLOR_MUTED_TEXT, |value| {
                QualityLevel::assess(*sensor, value).foreground_color()
            });

            // Coloured sensor name (e.g. "Temp").
            Text::new(
                sensor.short_name(),
                Point::new(x, y),
                MonoTextStyle::new(font, quality_color),
            )
            .draw(display)?;

            // Remainder of the segment (":21.3°C") in white for readability.
            let remainder = &segment.as_str()[sensor.short_name().len()..];
            Text::new(
                remainder,
                Point::new(x + name_width, y),
                MonoTextStyle::new(font, WHITE),
            )
            .draw(display)?;

            x += segment_width;
            first_on_line = false;
        }

        Ok(y + lines.line_height)
    }
}

/// Vertical metrics of the log feed.
struct LogLines {
    font: &'static MonoFont<'static>,
    line_height: i32,
    first_baseline: i32,
    max_baseline: i32,
}

/// Horizontal advance of one glyph in `font`.
fn glyph_advance_px(font: &MonoFont<'_>) -> i32 {
    (font.character_size.width + font.character_spacing) as i32
}

// ---------------------------------------------------------------------------
// Round layout
// ---------------------------------------------------------------------------

impl MonitorPage {
    fn draw_round<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        frame: &RoundFrame,
    ) -> Result<(), D::Error> {
        frame.draw_background(display)?;
        frame.draw_title(display, PAGE_TITLE, true, COLOR_HEADER_TEXT)?;
        let log_top = self.draw_round_live_values(display, frame)?;
        self.draw_round_log(display, frame, log_top)
    }

    /// Centred live values, one sensor per line, name coloured by quality.
    /// Returns the y below the separator, where the log starts.
    fn draw_round_live_values<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        frame: &RoundFrame,
    ) -> Result<i32, D::Error> {
        let font = frame.caption_font();
        let line_height = (font.character_size.height + ROUND_LINE_SPACING_PX) as i32;
        let mut y = frame.content_top() + line_height / 2;
        for (idx, sensor) in SensorType::ALL.iter().enumerate() {
            let text = self.live_value_text(idx, *sensor);
            let name_color = self.last_values[idx].map_or(COLOR_MUTED_TEXT, |value| {
                QualityLevel::assess(*sensor, value).foreground_color()
            });
            Self::draw_centered_two_tone(
                display,
                font,
                &text,
                sensor.short_name().len(),
                name_color,
                Point::new(frame.center().x, y),
            )?;
            y += line_height;
        }

        let separator_width = frame.diameter() * ROUND_SEPARATOR_WIDTH_PERCENT / 100;
        let separator_y = y - line_height / 2 + ROUND_LINE_SPACING_PX as i32;
        Rectangle::new(
            Point::new(frame.center().x - (separator_width / 2) as i32, separator_y),
            Size::new(separator_width, 1),
        )
        .into_styled(PrimitiveStyle::with_fill(COLOR_MUTED_TEXT))
        .draw(display)?;
        Ok(separator_y + ROUND_LINE_SPACING_PX as i32)
    }

    /// Draw `text` centred on `center` (vertically by its middle), the first
    /// `split` bytes in `head_color` and the rest in white.
    fn draw_centered_two_tone<D: DrawTarget<Color = Rgb565>>(
        display: &mut D,
        font: &MonoFont<'_>,
        text: &str,
        split: usize,
        head_color: Rgb565,
        center: Point,
    ) -> Result<(), D::Error> {
        let advance = glyph_advance_px(font);
        let width = text.chars().count() as i32 * advance;
        let left = center.x - width / 2;
        let (head, tail) = text.split_at(split.min(text.len()));
        let style_for = |color| MonoTextStyle::new(font, color);
        let position = Point::new(left, center.y);
        let tail_position = position + Point::new(head.chars().count() as i32 * advance, 0);
        Text::with_baseline(head, position, style_for(head_color), Baseline::Middle)
            .draw(display)?;
        Text::with_baseline(tail, tail_position, style_for(WHITE), Baseline::Middle)
            .draw(display)?;
        Ok(())
    }

    /// The log, unboxed, each line spanning the chord at its height.
    fn draw_round_log<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        frame: &RoundFrame,
        top_y: i32,
    ) -> Result<(), D::Error> {
        let font = frame.detail_font();
        let line_height = (font.character_size.height + ROUND_LINE_SPACING_PX) as i32;
        let glyph_height = font.character_size.height;
        let lines = LogLines {
            font,
            line_height,
            first_baseline: top_y + line_height,
            max_baseline: frame.content_bottom(),
        };
        // A line's glyphs sit above its baseline, so test the chord over them.
        let span_at = |baseline: i32| {
            let band = frame.band(baseline - glyph_height as i32, glyph_height);
            (band.top_left.x, band.top_left.x + band.size.width as i32)
        };
        self.draw_log_lines(display, &lines, &span_at)
    }
}

// ---------------------------------------------------------------------------
// Page trait
// ---------------------------------------------------------------------------

impl Page for MonitorPage {
    fn id(&self) -> PageId {
        PageId::Monitor
    }

    fn title(&self) -> &str {
        "Monitor"
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        if let TouchEvent::Press(point) = event
            && self.back_touch_bounds().contains(point.to_point())
        {
            return Some(Action::GoBack);
        }
        None
    }

    fn update(&mut self) {}

    fn on_event(&mut self, event: &PageEvent) -> bool {
        match event {
            PageEvent::SensorUpdate(data) => {
                self.ingest_sensor_data(data);
                // Logged even when every sensor is missing: the dashes are news.
                self.push_log_entry(LogEntry::Sensor(*data));
                self.dirty = true;
                true
            }
            PageEvent::StorageEvent(storage_event) => {
                let mut log_msg = HeaplessString::<LOG_ENTRY_CAPACITY>::new();
                match storage_event {
                    StorageEvent::RawSample { sensor, value, .. } => {
                        let _ = write!(log_msg, "[Raw] {}: {:.2}", sensor, value);
                    }
                    StorageEvent::Rollup {
                        interval, count, ..
                    } => {
                        let _ = write!(log_msg, "[Rollup] {}: {}", interval, count);
                    }
                }
                self.add_text_entry(&log_msg);
                self.dirty = true;
                true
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

impl Drawable for MonitorPage {
    fn draw<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        if !self.dirty {
            return Ok(());
        }

        if let Some(frame) = self.round {
            return self.draw_round(display, &frame);
        }

        display.clear(COLOR_BACKGROUND)?;
        self.draw_header(display)?;
        self.draw_sensor_values(display)?;
        self.draw_log_feed(display)?;

        Ok(())
    }

    fn bounds(&self) -> Rectangle {
        self.bounds
    }

    fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn mark_clean(&mut self) {
        self.dirty = false;
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Position of CO2 in [`SensorType::ALL`].
    const CO2_SLOT: usize = 2;

    fn reading_with_co2(co2: Option<f32>) -> SensorData {
        SensorData {
            temperature: Some(21.0),
            humidity: Some(45.0),
            co2,
            lux: Some(300.0),
            pressure: Some(1013.0),
            timestamp: 0,
        }
    }

    #[test]
    fn missing_segments_show_a_dash() {
        assert_eq!(
            MonitorPage::format_sensor_segment(SensorType::Co2, None).as_str(),
            "CO2:--"
        );
        assert_eq!(
            MonitorPage::format_sensor_segment(SensorType::Co2, Some(612.4)).as_str(),
            "CO2:612ppm"
        );
    }

    #[test]
    fn live_values_follow_a_sensor_out_and_back() {
        let mut page = MonitorPage::new(DisplayProfile::rectangular(320, 240));
        assert_eq!(SensorType::ALL[CO2_SLOT], SensorType::Co2);

        page.on_event(&PageEvent::SensorUpdate(reading_with_co2(Some(600.0))));
        assert_eq!(
            page.live_value_text(CO2_SLOT, SensorType::Co2),
            "CO2: 600ppm"
        );

        page.on_event(&PageEvent::SensorUpdate(reading_with_co2(None)));
        assert_eq!(page.live_value_text(CO2_SLOT, SensorType::Co2), "CO2: --");

        page.on_event(&PageEvent::SensorUpdate(reading_with_co2(Some(650.0))));
        assert_eq!(
            page.live_value_text(CO2_SLOT, SensorType::Co2),
            "CO2: 650ppm"
        );
    }
}
