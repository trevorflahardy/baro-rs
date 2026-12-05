//! Monitor page: every sensor's live reading and a feed of recent events.
//!
//! The top of the page is a table, one row per sensor. Below it the newest
//! log entries flow in quiet type, wrapped to the width the glass allows at
//! each line.

use core::fmt::Write;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use heapless::{String as HeaplessString, Vec};

use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::page::Page;
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::ui::core::{Action, PageEvent, PageId, SensorData, StorageEvent, TouchEvent};
use crate::ui::gfx::{Canvas, Font, HAlign, LEFT_MIDDLE, RIGHT_MIDDLE, VAlign, fill_circle};
use crate::ui::kit::{Look, draw_header};
use crate::ui::reading::write_reading;
use crate::ui::styling::colors::GRAY;
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND, COLOR_STROKE, LIGHT_GRAY, WHITE};

const PAGE_TITLE: &str = "Monitor";

const SENSOR_COUNT: usize = SensorType::ALL.len();

/// Distance between the centres of consecutive table rows, at the
/// reference panel.
const ROW_PITCH_REF_PX: u32 = 38;
/// Centre of the first table row below the header zone.
const FIRST_ROW_OFFSET_REF_PX: u32 = 14;
/// Width of the table.
const TABLE_WIDTH_REF_PX: u32 = 310;
/// Radius of the quality dot leading each row.
const DOT_RADIUS_REF_PX: u32 = 6;
const DOT_MIN_RADIUS_PX: u32 = 2;
/// Distance from the table's left edge to the sensor name.
const NAME_INSET_REF_PX: u32 = 26;
/// Space between a value and its unit.
const UNIT_GAP_REF_PX: u32 = 6;
/// Width reserved for the unit, so values line up in a column.
const UNIT_COLUMN_REF_PX: u32 = 52;

/// Gap between the table and the rule above the log.
const RULE_OFFSET_REF_PX: u32 = 4;
/// Width of the rule, as a share of the table.
const RULE_WIDTH_PERCENT: u32 = 40;
const PERCENT: u32 = 100;
/// Gap between the rule and the first log line.
const LOG_OFFSET_REF_PX: u32 = 22;
/// Extra space between log lines, on top of the font's line height.
const LOG_LINE_GAP_PX: u32 = 2;
/// Clear space between log text and the edge of the glass.
const LOG_SIDE_MARGIN_REF_PX: u32 = 30;
/// Rows at the bottom of the panel the log leaves empty.
const LOG_BOTTOM_MARGIN_REF_PX: u32 = 34;

/// Log entries kept; the oldest is dropped first.
const MAX_LOG_ENTRIES: usize = 20;
/// Longest text entry, in bytes.
const LOG_ENTRY_CAPACITY: usize = 96;
/// Longest "name:value unit" segment of a sensor entry, in bytes.
const LOG_SEGMENT_CAPACITY: usize = 24;
/// Longest line the log draws, in bytes.
const LOG_LINE_CAPACITY: usize = 128;
/// Separates segments on a log line.
const LOG_SEGMENT_SEPARATOR: &str = "  ";

/// Log text is quieter than the live table above it.
const LOG_COLOR: Rgb565 = GRAY;

/// One item in the monitor log.
///
/// `Sensor` entries are formatted at draw time, one segment per sensor;
/// `Text` entries are single messages (raw samples, rollups).
#[derive(Clone)]
enum LogEntry {
    Sensor(SensorData),
    Text(HeaplessString<LOG_ENTRY_CAPACITY>),
}

type LogLine = HeaplessString<LOG_LINE_CAPACITY>;

/// Live sensor readings and the event log.
pub struct MonitorPage {
    look: Look,
    log_entries: Vec<LogEntry, MAX_LOG_ENTRIES>,
    /// Latest reading per sensor, in [`SensorType::ALL`] order.
    last_values: [Option<f32>; SENSOR_COUNT],
    dirty: bool,
}

impl MonitorPage {
    pub fn new(profile: DisplayProfile) -> Self {
        Self {
            look: Look::new(profile),
            log_entries: Vec::new(),
            last_values: [None; SENSOR_COUNT],
            dirty: true,
        }
    }

    pub fn init(&mut self) {
        self.dirty = true;
    }

    /// Show the most recent reading the store holds.
    pub fn load_from_store(&mut self, store: &SensorDataStore) {
        if let Some(data) = store.latest() {
            self.ingest_sensor_data(data);
            self.dirty = true;
        }
    }

    fn ingest_sensor_data(&mut self, data: &SensorData) {
        for (slot, sensor) in self.last_values.iter_mut().zip(SensorType::ALL.iter()) {
            *slot = sensor.value_from(data);
        }
    }

    /// "CO2:612ppm", or "CO2:--" for a sensor without a reading.
    fn format_sensor_segment(
        sensor: SensorType,
        value: Option<f32>,
    ) -> HeaplessString<LOG_SEGMENT_CAPACITY> {
        let mut buf = HeaplessString::<LOG_SEGMENT_CAPACITY>::new();
        let _ = write!(buf, "{}:", sensor.short_name());
        let _ = write_reading(&mut buf, value, sensor.log_precision());
        if value.is_some() {
            let _ = buf.push_str(sensor.unit());
        }
        buf
    }

    fn push_log_entry(&mut self, entry: LogEntry) {
        if self.log_entries.is_full() {
            self.log_entries.remove(0);
        }
        // Cannot fail: a slot was just freed if the log was full.
        let _ = self.log_entries.push(entry);
    }

    fn add_text_entry(&mut self, message: &str) {
        let mut buf = HeaplessString::<LOG_ENTRY_CAPACITY>::new();
        let _ = buf.push_str(message);
        self.push_log_entry(LogEntry::Text(buf));
    }

    fn row_center_y(&self, index: usize) -> i32 {
        let first = self.look.content_top() + self.look.px(FIRST_ROW_OFFSET_REF_PX) as i32;
        first + (index as u32 * self.look.px(ROW_PITCH_REF_PX)) as i32
    }

    /// Left and right edges of the table.
    fn table_span(&self) -> (i32, i32) {
        let half = self.look.px(TABLE_WIDTH_REF_PX) as i32 / 2;
        let center = self.look.profile.center().x;
        (center - half, center + half)
    }

    /// Row just below the last table row.
    fn table_bottom(&self) -> i32 {
        self.row_center_y(SENSOR_COUNT - 1) + self.look.px(ROW_PITCH_REF_PX) as i32 / 2
    }

    fn draw_table<D: Canvas>(&self, display: &mut D) {
        let (left, right) = self.table_span();
        let type_scale = self.look.type_scale;
        let dot_radius = self.look.px(DOT_RADIUS_REF_PX).max(DOT_MIN_RADIUS_PX);
        let name_x = left + self.look.px(NAME_INSET_REF_PX) as i32;
        let unit_x = right - self.look.px(UNIT_COLUMN_REF_PX) as i32;
        let value_x = unit_x - self.look.px(UNIT_GAP_REF_PX) as i32;

        for (index, sensor) in SensorType::ALL.iter().enumerate() {
            let y = self.row_center_y(index);
            let value = self.last_values[index];
            let dot_color = value.map_or(COLOR_STROKE, |value| {
                QualityLevel::assess(*sensor, value).foreground_color()
            });
            let dot = Point::new(left + dot_radius as i32, y);
            fill_circle(display, dot, dot_radius, dot_color);
            type_scale.caption.draw(
                display,
                sensor.name(),
                Point::new(name_x, y),
                LEFT_MIDDLE,
                LIGHT_GRAY,
            );

            let mut text = HeaplessString::<16>::new();
            let _ = write_reading(&mut text, value, sensor.log_precision());
            let color = if value.is_some() { WHITE } else { LIGHT_GRAY };
            type_scale
                .strong
                .draw(display, &text, Point::new(value_x, y), RIGHT_MIDDLE, color);
            if value.is_some() {
                type_scale.caption.draw(
                    display,
                    sensor.unit(),
                    Point::new(unit_x, y),
                    LEFT_MIDDLE,
                    LIGHT_GRAY,
                );
            }
        }
    }

    fn draw_rule<D: Canvas>(&self, display: &mut D) -> Result<(), D::Error> {
        let (left, right) = self.table_span();
        let width = (right - left) as u32 * RULE_WIDTH_PERCENT / PERCENT;
        let y = self.table_bottom() + self.look.px(RULE_OFFSET_REF_PX) as i32;
        let x = self.look.profile.center().x - width as i32 / 2;
        display.fill_solid(
            &Rectangle::new(Point::new(x, y), Size::new(width, 1)),
            COLOR_FOREGROUND,
        )
    }

    /// The segments an entry is made of, newest reading first in the log.
    fn for_each_segment(entry: &LogEntry, mut visit: impl FnMut(&str)) {
        match entry {
            LogEntry::Text(text) => visit(text),
            LogEntry::Sensor(data) => {
                for sensor in SensorType::ALL {
                    visit(&Self::format_sensor_segment(
                        *sensor,
                        sensor.value_from(data),
                    ));
                }
            }
        }
    }

    /// The log, newest entry first, each wrapped to the glass.
    fn draw_log<D: Canvas>(&self, display: &mut D) {
        let font = self.look.type_scale.caption;
        let pitch = (font.line_height() + LOG_LINE_GAP_PX) as i32;
        let first_y = self.table_bottom()
            + self.look.px(RULE_OFFSET_REF_PX + LOG_OFFSET_REF_PX) as i32
            + font.cap_height_px / 2;
        let last_y =
            self.look.profile.height_px() as i32 - self.look.px(LOG_BOTTOM_MARGIN_REF_PX) as i32;
        let mut writer = LogWriter {
            look: &self.look,
            font,
            y: first_y,
            pitch,
            last_y,
            line: LogLine::new(),
        };

        for entry in self.log_entries.iter().rev() {
            if writer.is_full() {
                break;
            }
            Self::for_each_segment(entry, |segment| writer.add(display, segment));
            writer.flush(display);
        }
    }
}

/// Lays log segments out into centred lines, each as wide as the glass
/// allows at its height.
struct LogWriter<'a> {
    look: &'a Look,
    font: &'static Font,
    /// Centre row of the line being filled.
    y: i32,
    pitch: i32,
    /// Lowest row a line may be centred on.
    last_y: i32,
    line: LogLine,
}

impl LogWriter<'_> {
    fn is_full(&self) -> bool {
        self.y > self.last_y
    }

    /// Width available to the line being filled.
    fn line_width(&self) -> u32 {
        let margin = self.look.px(LOG_SIDE_MARGIN_REF_PX);
        let top = self.y - self.font.cap_height_px / 2;
        self.look
            .profile
            .safe_band(top, self.font.cap_height_px as u32, margin)
            .size
            .width
    }

    /// Append `segment`, starting a new line first when it does not fit.
    fn add<D: Canvas>(&mut self, display: &mut D, segment: &str) {
        let separator = if self.line.is_empty() {
            ""
        } else {
            LOG_SEGMENT_SEPARATOR
        };
        let needed = self.font.text_width(&self.line)
            + self.font.text_width(separator)
            + self.font.text_width(segment);
        if !self.line.is_empty() && needed > self.line_width() {
            self.flush(display);
            let _ = self.line.push_str(segment);
        } else {
            let _ = self.line.push_str(separator);
            let _ = self.line.push_str(segment);
        }
    }

    /// Draw the line being filled and move to the next row.
    fn flush<D: Canvas>(&mut self, display: &mut D) {
        if self.line.is_empty() {
            return;
        }
        if !self.is_full() {
            let anchor = Point::new(self.look.profile.center().x, self.y);
            let align = (HAlign::Center, VAlign::Middle);
            self.font
                .draw(display, &self.line, anchor, align, LOG_COLOR);
        }
        self.line.clear();
        self.y += self.pitch;
    }
}

impl Page for MonitorPage {
    fn id(&self) -> PageId {
        PageId::Monitor
    }

    fn title(&self) -> &str {
        PAGE_TITLE
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        if let TouchEvent::Press(point) = event
            && self.look.header_zone().contains(point.to_point())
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

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        draw_header(display, &self.look, PAGE_TITLE, true);
        self.draw_table(display);
        self.draw_rule(display)?;
        self.draw_log(display);
        Ok(())
    }

    fn bounds(&self) -> Rectangle {
        self.look.profile.bounds()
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
    use crate::framebuffer::FrameBuffer;

    /// Position of CO2 in [`SensorType::ALL`].
    const CO2_SLOT: usize = 2;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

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
        assert_eq!(page.last_values[CO2_SLOT], Some(600.0));

        page.on_event(&PageEvent::SensorUpdate(reading_with_co2(None)));
        assert_eq!(page.last_values[CO2_SLOT], None);

        page.on_event(&PageEvent::SensorUpdate(reading_with_co2(Some(650.0))));
        assert_eq!(page.last_values[CO2_SLOT], Some(650.0));
    }

    #[test]
    fn the_log_keeps_only_the_newest_entries() {
        let mut page = MonitorPage::new(DisplayProfile::ROUND_466);
        for _ in 0..MAX_LOG_ENTRIES + 5 {
            page.on_event(&PageEvent::SensorUpdate(reading_with_co2(Some(600.0))));
        }
        page.add_text_entry("newest");
        assert_eq!(page.log_entries.len(), MAX_LOG_ENTRIES);
        assert!(matches!(
            page.log_entries.last(),
            Some(LogEntry::Text(text)) if text.as_str() == "newest"
        ));
    }

    #[test]
    fn table_rows_sit_inside_the_glass() {
        for profile in PROFILES {
            let page = MonitorPage::new(profile);
            let (left, right) = page.table_span();
            for index in 0..SENSOR_COUNT {
                let y = page.row_center_y(index);
                assert!(profile.is_visible(Point::new(left, y)), "{profile:?}");
                assert!(profile.is_visible(Point::new(right - 1, y)), "{profile:?}");
            }
            assert!(page.table_bottom() < profile.height_px() as i32);
        }
    }

    #[test]
    fn a_full_log_draws_only_inside_the_glass() {
        for profile in PROFILES {
            let mut page = MonitorPage::new(profile);
            for _ in 0..MAX_LOG_ENTRIES {
                page.on_event(&PageEvent::SensorUpdate(reading_with_co2(None)));
            }
            let mut canvas = FrameBuffer::new(&profile);
            assert!(page.draw_page(&mut canvas).is_ok());
            for y in 0..profile.height_px() as i32 {
                for x in 0..profile.width_px() as i32 {
                    let point = Point::new(x, y);
                    if !profile.is_visible(point) {
                        assert_eq!(canvas.pixel(point), Rgb565::BLACK, "{profile:?} {point:?}");
                    }
                }
            }
        }
    }
}
