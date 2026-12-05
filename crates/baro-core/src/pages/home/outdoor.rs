//! Home page with status banner and priority-sorted sensor list
//!
//! Displays a status banner showing overall air quality at a glance,
//! followed by a vertically scrollable list of sensor rows sorted worst-first.
//! Tapping a sensor row navigates to its trend page; tapping the
//! gear icon navigates to settings.
//!
//! When any sensor reaches `Bad` quality, an alert overlay appears
//! that must be manually dismissed (with a 5-minute per-sensor cooldown).
//!
//! On round panels the title sits under the top of the bezel, banner and
//! rows are centred and as wide as the chord at their height, the scroll
//! position is an arc on the right of the bezel and the settings gear moves
//! to the bottom cap.

use core::fmt::Write;

use embedded_graphics::Drawable as EgDrawable;
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::iso_8859_1::{FONT_6X10, FONT_10X20};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{
    PrimitiveStyle, PrimitiveStyleBuilder, Rectangle, RoundedRectangle,
};
use embedded_graphics::text::{Alignment, Text};

use super::status_icon::{
    STATUS_ICON_GAP_PX, STATUS_ICON_SIZE_PX, draw_status_icon, needs_attention,
};
use crate::config::TemperatureUnit;
use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::page::Page;
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::ui::core::{
    Action, Drawable, PageEvent, PageId, SensorData, TouchEvent, TouchPoint, Touchable,
};
use crate::ui::layouts::scrollable::{ScrollDirection, ScrollableContainer};
use crate::ui::reading::write_reading;
use crate::ui::round::RoundFrame;
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND, WHITE};

// ---------------------------------------------------------------------------
// Layout constants
// ---------------------------------------------------------------------------

/// Height of the top header bar
const HEADER_HEIGHT_PX: u32 = 36;

/// Height of the status banner
const BANNER_HEIGHT_PX: u32 = 44;

/// Y position of the banner (header + gap)
const BANNER_Y_OFFSET: u32 = HEADER_HEIGHT_PX + 2;

/// Y position of the sensor list (banner bottom + gap)
const LIST_Y_OFFSET: u32 = BANNER_Y_OFFSET + BANNER_HEIGHT_PX + 2;

/// Height of each sensor row
const ROW_HEIGHT_PX: u32 = 36;

/// Vertical gap between rows
const ROW_GAP_PX: u32 = 2;

/// Horizontal padding for list area
const LIST_PADDING_X: u32 = 8;

/// Corner radius for cards and banner
const CORNER_RADIUS: u32 = 12;

/// Maximum number of sensors the home page can display
const MAX_HOME_SENSORS: usize = 8;

/// Alert cooldown period in seconds
const ALERT_COOLDOWN_SECS: u64 = 300;

/// Width/height of the settings gear icon touch target
const SETTINGS_TOUCH_WIDTH: u32 = 44;

/// Title shown in the header
const PAGE_TITLE: &str = "AIR AROUND YOU";

/// Settings affordance (a gear stand-in)
const SETTINGS_GLYPH: &str = "*";

/// Shift of a row's value right of centre, balancing the quality bar
const VALUE_OFFSET_BESIDE_BAR_PX: i32 = 10;

/// The 6x10 capitals end one row above the baseline; the status icon is
/// centred on the capitals, not on the baseline
const CAPITALS_BASELINE_GAP_PX: i32 = 1;

/// Width of one 6x10 glyph, for centring the banner's status line
const BANNER_GLYPH_ADVANCE_PX: i32 = 6;

/// Pill corner radius
const PILL_CORNER_RADIUS: u32 = 4;

// ---------------------------------------------------------------------------
// Quality bar constants
// ---------------------------------------------------------------------------

/// Number of segments in the quality bar
const QUALITY_BAR_SEGMENTS: usize = 4;

/// Width of each quality bar segment
const QUALITY_BAR_SEG_WIDTH: u32 = 6;

/// Height of each quality bar segment
const QUALITY_BAR_SEG_HEIGHT: u32 = 10;

/// Gap between quality bar segments
const QUALITY_BAR_GAP: u32 = 2;

// ---------------------------------------------------------------------------
// Alert overlay constants
// ---------------------------------------------------------------------------

/// Width of the alert dialog box
const ALERT_BOX_WIDTH: u32 = 240;

/// Height of the alert dialog box
const ALERT_BOX_HEIGHT: u32 = 120;

/// Width of the dismiss button
const ALERT_BTN_WIDTH: u32 = 80;

/// Height of the dismiss button
const ALERT_BTN_HEIGHT: u32 = 24;

/// Bottom margin of the dismiss button inside the alert box
const ALERT_BTN_BOTTOM_MARGIN: u32 = 12;

// ---------------------------------------------------------------------------
// Colors
// ---------------------------------------------------------------------------

/// Header text color (muted)
const COLOR_HEADER_TEXT: Rgb565 = Rgb565::new(20, 40, 20);

/// Muted text for labels
const COLOR_MUTED_TEXT: Rgb565 = Rgb565::new(18, 36, 18);

/// Semi-transparent overlay (dark)
const COLOR_OVERLAY: Rgb565 = Rgb565::new(5, 10, 5);

// ---------------------------------------------------------------------------
// Default sensor assignment
// ---------------------------------------------------------------------------

const DEFAULT_SENSORS: [SensorType; 5] = [
    SensorType::Temperature,
    SensorType::Humidity,
    SensorType::Co2,
    SensorType::Lux,
    SensorType::Pressure,
];

// ---------------------------------------------------------------------------
// SensorRow
// ---------------------------------------------------------------------------

/// A single sensor row in the priority-sorted list.
struct SensorRow {
    sensor: SensorType,
    quality: QualityLevel,
    latest_value: Option<f32>,
    dirty: bool,
}

impl SensorRow {
    fn new(sensor: SensorType) -> Self {
        Self {
            sensor,
            quality: QualityLevel::Good,
            latest_value: None,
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
    }

    /// Position in the worst-first list: by quality, rows without a reading
    /// after every row that has one.
    fn sort_key(&self) -> u8 {
        match self.latest_value {
            Some(_) => self.quality.sort_key(),
            None => u8::MAX,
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

    /// Draw a quality bar (filled segments based on quality level)
    fn draw_quality_bar<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        x: i32,
        y: i32,
    ) -> Result<(), D::Error> {
        let filled_count = match self.quality {
            QualityLevel::Bad => 1,
            QualityLevel::Poor => 2,
            QualityLevel::Good => 3,
            QualityLevel::Excellent => 4,
        };

        for i in 0..QUALITY_BAR_SEGMENTS {
            let seg_x = x + (i as u32 * (QUALITY_BAR_SEG_WIDTH + QUALITY_BAR_GAP)) as i32;
            let color = if i < filled_count {
                self.quality.foreground_color()
            } else {
                COLOR_MUTED_TEXT
            };

            Rectangle::new(
                Point::new(seg_x, y),
                Size::new(QUALITY_BAR_SEG_WIDTH, QUALITY_BAR_SEG_HEIGHT),
            )
            .into_styled(PrimitiveStyle::with_fill(color))
            .draw(display)?;
        }

        Ok(())
    }

    /// Draw the row at the given bounds
    ///
    /// Narrow rows (round panels) leave out the quality bar and centre the
    /// value.
    fn draw<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        bounds: Rectangle,
        temperature_unit: TemperatureUnit,
        show_quality_bar: bool,
    ) -> Result<(), D::Error> {
        // Row background
        RoundedRectangle::with_equal_corners(
            bounds,
            Size::new(PILL_CORNER_RADIUS, PILL_CORNER_RADIUS),
        )
        .into_styled(PrimitiveStyle::with_fill(COLOR_FOREGROUND))
        .draw(display)?;

        let row_center_y = bounds.top_left.y + (bounds.size.height / 2) as i32 + 4;
        let text_style = MonoTextStyle::new(&FONT_6X10, WHITE);

        // A missing reading has no quality: no alert icon, bar or label.
        let has_reading = self.latest_value.is_some();

        // Alert indicator for Poor/Bad
        let label_x = bounds.top_left.x + 10;
        if has_reading && needs_attention(self.quality) {
            // Poor or Bad — show alert triangle
            let icon_center = Point::new(
                label_x + (STATUS_ICON_SIZE_PX / 2) as i32,
                bounds.center().y,
            );
            draw_status_icon(display, self.quality, icon_center)?;
        }

        // Sensor label
        let name_x = label_x + 14;
        Text::with_alignment(
            self.sensor.short_name(),
            Point::new(name_x, row_center_y),
            MonoTextStyle::new(&FONT_6X10, COLOR_MUTED_TEXT),
            Alignment::Left,
        )
        .draw(display)?;

        // Value (large, centered), or the missing placeholder.
        // Convert temperature to the user's preferred unit; other sensors pass through.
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
        if has_reading {
            let _ = write!(buf, " {}", unit_str);
        }

        let offset_x = if show_quality_bar {
            VALUE_OFFSET_BESIDE_BAR_PX
        } else {
            0
        };
        let val_x = bounds.top_left.x + (bounds.size.width / 2) as i32 + offset_x;
        Text::with_alignment(
            &buf,
            Point::new(val_x, row_center_y),
            text_style,
            Alignment::Center,
        )
        .draw(display)?;

        if !has_reading {
            return Ok(());
        }

        // Quality bar + label (right side)
        let quality_total_width =
            QUALITY_BAR_SEGMENTS as u32 * (QUALITY_BAR_SEG_WIDTH + QUALITY_BAR_GAP);
        let right_x = bounds.top_left.x + bounds.size.width as i32 - 10;
        let bar_x = right_x - quality_total_width as i32 - 30;
        let bar_y = bounds.top_left.y + (bounds.size.height / 2) as i32
            - (QUALITY_BAR_SEG_HEIGHT / 2) as i32;

        if show_quality_bar {
            self.draw_quality_bar(display, bar_x, bar_y)?;
        }

        // Quality text label
        Text::with_alignment(
            self.quality.short_label(),
            Point::new(right_x, row_center_y),
            MonoTextStyle::new(&FONT_6X10, self.quality.foreground_color()),
            Alignment::Right,
        )
        .draw(display)?;

        Ok(())
    }
}

// ---------------------------------------------------------------------------
// StatusBanner
// ---------------------------------------------------------------------------

/// Draws the overall status banner with color-coded background.
struct StatusBanner {
    overall_quality: QualityLevel,
    worst_sensor_name: &'static str,
    attention_count: u8,
    /// Rows without a reading.
    missing_count: u8,
    dirty: bool,
}

/// Plural suffix for a count of sensors: "" for one, "s" otherwise.
fn plural_s(count: u8) -> &'static str {
    if count == 1 { "" } else { "s" }
}

impl StatusBanner {
    fn new() -> Self {
        Self {
            overall_quality: QualityLevel::Good,
            worst_sensor_name: "",
            attention_count: 0,
            missing_count: 0,
            dirty: true,
        }
    }

    /// Second banner line: sensors needing attention first, then missing
    /// ones, else "All sensors nominal".
    fn subtitle(&self) -> heapless::String<32> {
        let mut text = heapless::String::new();
        if self.attention_count > 0 {
            let _ = write!(
                text,
                "{} sensor{} need{} attention",
                self.attention_count,
                plural_s(self.attention_count),
                if self.attention_count == 1 { "s" } else { "" },
            );
        } else if self.missing_count > 0 {
            let _ = write!(
                text,
                "{} sensor{} missing",
                self.missing_count,
                plural_s(self.missing_count),
            );
        } else {
            let _ = text.push_str("All sensors nominal");
        }
        text
    }

    fn update(&mut self, rows: &[SensorRow], row_count: usize) {
        let qualities: heapless::Vec<QualityLevel, MAX_HOME_SENSORS> = rows[..row_count]
            .iter()
            .filter(|r| r.latest_value.is_some())
            .map(|r| r.quality)
            .collect();

        let new_quality = QualityLevel::worst(&qualities);
        let new_count = qualities.iter().filter(|q| q.sort_key() <= 1).count() as u8;

        // Find worst sensor name
        let worst_name = rows[..row_count]
            .iter()
            .filter(|r| r.latest_value.is_some())
            .min_by_key(|r| r.quality.sort_key())
            .map(|r| r.sensor.short_name())
            .unwrap_or("");

        let new_missing = (row_count - qualities.len()) as u8;

        if new_quality != self.overall_quality
            || new_count != self.attention_count
            || new_missing != self.missing_count
            || worst_name != self.worst_sensor_name
        {
            self.overall_quality = new_quality;
            self.attention_count = new_count;
            self.missing_count = new_missing;
            self.worst_sensor_name = worst_name;
            self.dirty = true;
        }
    }

    fn draw<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        bounds: Rectangle,
    ) -> Result<(), D::Error> {
        // Banner background with quality color
        RoundedRectangle::with_equal_corners(bounds, Size::new(CORNER_RADIUS, CORNER_RADIUS))
            .into_styled(PrimitiveStyle::with_fill(
                self.overall_quality.background_color(),
            ))
            .draw(display)?;

        // Main status line: "(dot) ALL GOOD" or "(triangle) POOR - CO2"
        let mut status_buf = heapless::String::<32>::new();
        let _ = write!(status_buf, "{}", self.overall_quality.status_text());

        if needs_attention(self.overall_quality) && !self.worst_sensor_name.is_empty() {
            let _ = write!(status_buf, " - {}", self.worst_sensor_name);
        }

        let center_x = bounds.top_left.x + (bounds.size.width / 2) as i32;
        let line1_y = bounds.top_left.y + 18;
        self.draw_status_line(display, &status_buf, center_x, line1_y)?;

        // Subtitle
        let line2_y = line1_y + 16;
        Text::with_alignment(
            &self.subtitle(),
            Point::new(center_x, line2_y),
            MonoTextStyle::new(&FONT_6X10, COLOR_MUTED_TEXT),
            Alignment::Center,
        )
        .draw(display)?;

        Ok(())
    }

    /// Draw the status icon followed by `text`, the pair centred on
    /// `center_x`, the text sitting on `baseline_y`.
    fn draw_status_line<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        text: &str,
        center_x: i32,
        baseline_y: i32,
    ) -> Result<(), D::Error> {
        let icon_width = STATUS_ICON_SIZE_PX as i32 + STATUS_ICON_GAP_PX;
        let text_width = text.chars().count() as i32 * BANNER_GLYPH_ADVANCE_PX;
        let left = center_x - (icon_width + text_width) / 2;
        let icon_center = Point::new(
            left + (STATUS_ICON_SIZE_PX / 2) as i32,
            baseline_y - (STATUS_ICON_SIZE_PX / 2) as i32 - CAPITALS_BASELINE_GAP_PX,
        );
        draw_status_icon(display, self.overall_quality, icon_center)?;
        Text::with_alignment(
            text,
            Point::new(left + icon_width, baseline_y),
            MonoTextStyle::new(&FONT_6X10, self.overall_quality.foreground_color()),
            Alignment::Left,
        )
        .draw(display)?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// AlertOverlay
// ---------------------------------------------------------------------------

/// Modal overlay shown when a sensor reaches Bad quality.
struct AlertOverlay {
    active: bool,
    sensor: SensorType,
    value: f32,
    quality: QualityLevel,
    cooldowns: [u64; MAX_HOME_SENSORS],
}

impl AlertOverlay {
    fn new() -> Self {
        Self {
            active: false,
            sensor: SensorType::Temperature,
            value: 0.0,
            quality: QualityLevel::Bad,
            cooldowns: [0; MAX_HOME_SENSORS],
        }
    }

    /// Compute the dismiss button bounds dynamically from the page bounds
    fn dismiss_bounds(page_bounds: Rectangle) -> Rectangle {
        let box_x = page_bounds.top_left.x
            + (page_bounds.size.width.saturating_sub(ALERT_BOX_WIDTH) / 2) as i32;
        let box_y = page_bounds.top_left.y
            + (page_bounds.size.height.saturating_sub(ALERT_BOX_HEIGHT) / 2) as i32;

        let btn_x = box_x + (ALERT_BOX_WIDTH / 2) as i32 - (ALERT_BTN_WIDTH / 2) as i32;
        let btn_y = box_y + ALERT_BOX_HEIGHT as i32
            - ALERT_BTN_HEIGHT as i32
            - ALERT_BTN_BOTTOM_MARGIN as i32;

        Rectangle::new(
            Point::new(btn_x, btn_y),
            Size::new(ALERT_BTN_WIDTH, ALERT_BTN_HEIGHT),
        )
    }

    /// Check if an alert should be triggered for a sensor
    fn check_trigger(&mut self, rows: &[SensorRow], row_count: usize, timestamp: u64) {
        if self.active {
            return;
        }

        for row in &rows[..row_count] {
            if row.quality == QualityLevel::Bad
                && let Some(val) = row.latest_value
            {
                let sensor_idx = row.sensor.index();
                if sensor_idx < MAX_HOME_SENSORS
                    && timestamp.saturating_sub(self.cooldowns[sensor_idx]) >= ALERT_COOLDOWN_SECS
                {
                    self.active = true;
                    self.sensor = row.sensor;
                    self.value = val;
                    self.quality = row.quality;
                    return;
                }
            }
        }
    }

    /// Dismiss the current alert
    fn dismiss(&mut self, timestamp: u64) {
        if self.active {
            let idx = self.sensor.index();
            if idx < MAX_HOME_SENSORS {
                self.cooldowns[idx] = timestamp;
            }
            self.active = false;
        }
    }

    fn draw<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        page_bounds: Rectangle,
        temperature_unit: TemperatureUnit,
    ) -> Result<(), D::Error> {
        if !self.active {
            return Ok(());
        }

        // Semi-transparent overlay (draw a dark rectangle over the whole page)
        page_bounds
            .into_styled(PrimitiveStyle::with_fill(COLOR_OVERLAY))
            .draw(display)?;

        // Alert box centered on screen
        let box_x = page_bounds.top_left.x
            + (page_bounds.size.width.saturating_sub(ALERT_BOX_WIDTH) / 2) as i32;
        let box_y = page_bounds.top_left.y
            + (page_bounds.size.height.saturating_sub(ALERT_BOX_HEIGHT) / 2) as i32;

        let alert_rect = Rectangle::new(
            Point::new(box_x, box_y),
            Size::new(ALERT_BOX_WIDTH, ALERT_BOX_HEIGHT),
        );

        // Alert box background
        RoundedRectangle::with_equal_corners(alert_rect, Size::new(CORNER_RADIUS, CORNER_RADIUS))
            .into_styled(
                PrimitiveStyleBuilder::new()
                    .fill_color(self.quality.background_color())
                    .stroke_color(self.quality.foreground_color())
                    .stroke_width(2)
                    .build(),
            )
            .draw(display)?;

        let center_x = box_x + (ALERT_BOX_WIDTH / 2) as i32;

        // Title: "! CO2 LEVEL HIGH"
        let mut title_buf = heapless::String::<32>::new();
        let _ = write!(title_buf, "! {} LEVEL HIGH", self.sensor.short_name());
        Text::with_alignment(
            &title_buf,
            Point::new(center_x, box_y + 30),
            MonoTextStyle::new(&FONT_6X10, self.quality.foreground_color()),
            Alignment::Center,
        )
        .draw(display)?;

        // Value — convert temperature to user's preferred unit
        let (display_val, unit_str) = if self.sensor == SensorType::Temperature {
            (
                temperature_unit.convert(self.value),
                temperature_unit.unit_label(),
            )
        } else {
            (self.value, self.sensor.unit())
        };

        let mut val_buf = heapless::String::<16>::new();
        let _ = write_reading(&mut val_buf, Some(display_val), self.sensor.log_precision());
        let _ = write!(val_buf, " {}", unit_str);
        Text::with_alignment(
            &val_buf,
            Point::new(center_x, box_y + 58),
            MonoTextStyle::new(&FONT_10X20, WHITE),
            Alignment::Center,
        )
        .draw(display)?;

        // Dismiss button
        let btn_rect = Self::dismiss_bounds(page_bounds);

        RoundedRectangle::with_equal_corners(
            btn_rect,
            Size::new(PILL_CORNER_RADIUS, PILL_CORNER_RADIUS),
        )
        .into_styled(
            PrimitiveStyleBuilder::new()
                .fill_color(COLOR_FOREGROUND)
                .stroke_color(self.quality.foreground_color())
                .stroke_width(1)
                .build(),
        )
        .draw(display)?;

        Text::with_alignment(
            "DISMISS",
            Point::new(
                btn_rect.top_left.x + (ALERT_BTN_WIDTH / 2) as i32,
                btn_rect.top_left.y + 16,
            ),
            MonoTextStyle::new(&FONT_6X10, WHITE),
            Alignment::Center,
        )
        .draw(display)?;

        Ok(())
    }
}

// ---------------------------------------------------------------------------
// HomePage
// ---------------------------------------------------------------------------

/// Minimum drag distance (in pixels) to distinguish scroll from tap
const DRAG_THRESHOLD_PX: i32 = 8;

/// Home page showing status banner and priority-sorted sensor list.
pub struct HomePage {
    bounds: Rectangle,
    /// Set on round panels, which use the centred, chord-aware layout.
    round: Option<RoundFrame>,
    banner_bounds: Rectangle,
    list_viewport: Rectangle,
    banner: StatusBanner,
    rows: [SensorRow; MAX_HOME_SENSORS],
    row_count: usize,
    sort_order: [usize; MAX_HOME_SENSORS],
    scroll: ScrollableContainer,
    alert: AlertOverlay,
    settings_touch_bounds: Rectangle,
    last_timestamp: u64,
    /// Current temperature display unit (updated via `ConfigChanged` events).
    temperature_unit: TemperatureUnit,
    dirty: bool,
    /// Action deferred until Release (to distinguish taps from scrolls)
    pending_tap_action: Option<Action>,
    /// Original press point for drag-distance calculation
    press_origin: Option<TouchPoint>,
    /// Whether a drag exceeding the threshold has occurred since last press
    is_dragging: bool,
}

impl HomePage {
    /// Create the page for the panel described by `profile`.
    pub fn new(profile: DisplayProfile) -> Self {
        let bounds = profile.bounds();
        let round = RoundFrame::new(profile);
        let rows = [
            SensorRow::new(DEFAULT_SENSORS[0]),
            SensorRow::new(DEFAULT_SENSORS[1]),
            SensorRow::new(DEFAULT_SENSORS[2]),
            SensorRow::new(DEFAULT_SENSORS[3]),
            SensorRow::new(DEFAULT_SENSORS[4]),
            SensorRow::new(SensorType::Temperature), // unused slots
            SensorRow::new(SensorType::Temperature),
            SensorRow::new(SensorType::Temperature),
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

        let row_count = 5;
        let (banner_bounds, list_viewport) = match round {
            Some(frame) => Self::round_sections(&frame),
            None => (
                Self::rect_banner_bounds(bounds),
                Self::rect_list_viewport(bounds),
            ),
        };
        let content_height = Self::content_height(list_viewport, row_count);
        let scroll = ScrollableContainer::new(
            list_viewport,
            Size::new(list_viewport.size.width, content_height),
            ScrollDirection::Vertical,
        );

        Self {
            bounds,
            round,
            banner_bounds,
            list_viewport,
            banner: StatusBanner::new(),
            rows,
            row_count,
            sort_order: [0, 1, 2, 3, 4, 5, 6, 7],
            scroll,
            alert: AlertOverlay::new(),
            settings_touch_bounds,
            last_timestamp: 0,
            temperature_unit: TemperatureUnit::default(),
            dirty: true,
            pending_tap_action: None,
            press_origin: None,
            is_dragging: false,
        }
    }

    /// Kept for API compatibility.
    pub fn init(&mut self) {
        self.dirty = true;
    }

    /// Initialize the page from the centralized sensor data store.
    ///
    /// Restores latest sensor values so rows, banner, and alert state
    /// are populated immediately instead of waiting for the next sample.
    pub fn load_from_store(&mut self, store: &SensorDataStore) {
        if let Some(data) = store.latest() {
            self.last_timestamp = data.timestamp;
            self.update_rows(data);
            self.recompute_sort_order();
            self.banner.update(&self.rows, self.row_count);
            self.dirty = true;
        }
    }

    /// Banner below the header on rectangular panels.
    fn rect_banner_bounds(bounds: Rectangle) -> Rectangle {
        Rectangle::new(
            Point::new(
                bounds.top_left.x + LIST_PADDING_X as i32,
                bounds.top_left.y + BANNER_Y_OFFSET as i32,
            ),
            Size::new(
                bounds.size.width.saturating_sub(LIST_PADDING_X * 2),
                BANNER_HEIGHT_PX,
            ),
        )
    }

    /// Banner and list viewport on round panels: the banner opens the
    /// content area, and the list fills the full-width strip below it (rows
    /// themselves are narrowed to the chord).
    fn round_sections(frame: &RoundFrame) -> (Rectangle, Rectangle) {
        let banner = frame.row(frame.content_top(), BANNER_HEIGHT_PX);
        let list_top = frame.content_top() + (BANNER_HEIGHT_PX + ROW_GAP_PX) as i32;
        (banner, frame.strip(list_top, frame.content_bottom()))
    }

    /// Calculate the viewport rectangle for the scrollable sensor list
    fn rect_list_viewport(bounds: Rectangle) -> Rectangle {
        let x = bounds.top_left.x + LIST_PADDING_X as i32;
        let y = bounds.top_left.y + LIST_Y_OFFSET as i32;
        let width = bounds.size.width.saturating_sub(LIST_PADDING_X * 2);
        let height = bounds.size.height.saturating_sub(LIST_Y_OFFSET);

        Rectangle::new(Point::new(x, y), Size::new(width, height))
    }

    /// Height of each row: [`ROW_HEIGHT_PX`], stretched so the rows fill a
    /// viewport tall enough to show all of them.
    fn row_height(viewport: Rectangle, row_count: usize) -> u32 {
        if row_count == 0 {
            return ROW_HEIGHT_PX;
        }
        let gaps = (row_count as u32 - 1) * ROW_GAP_PX;
        let stretched = viewport.size.height.saturating_sub(gaps) / row_count as u32;
        stretched.max(ROW_HEIGHT_PX)
    }

    /// Calculate total content height for the given number of rows
    fn content_height(viewport: Rectangle, row_count: usize) -> u32 {
        if row_count == 0 {
            return 0;
        }
        let row_height = Self::row_height(viewport, row_count);
        (row_count as u32 * row_height) + ((row_count - 1) as u32 * ROW_GAP_PX)
    }

    /// Give every row its reading from `data`, missing ones included.
    fn update_rows(&mut self, data: &SensorData) {
        for row in &mut self.rows[..self.row_count] {
            row.update_value(row.sensor.value_from(data));
        }
    }

    /// Recompute the sort order (worst quality first, missing readings last)
    fn recompute_sort_order(&mut self) {
        for i in 0..self.row_count {
            self.sort_order[i] = i;
        }

        // Simple insertion sort (small N)
        for i in 1..self.row_count {
            let mut j = i;
            while j > 0
                && self.rows[self.sort_order[j]].sort_key()
                    < self.rows[self.sort_order[j - 1]].sort_key()
            {
                self.sort_order.swap(j, j - 1);
                j -= 1;
            }
        }
    }

    /// Calculate the screen-space bounds for a row, accounting for scroll offset
    fn row_screen_bounds(&self, visual_index: usize) -> Rectangle {
        let viewport = self.list_viewport;
        let scroll_y = self.scroll.scroll_offset().y;
        let width = viewport.size.width;
        let row_height = Self::row_height(viewport, self.row_count);

        let content_y = (visual_index as u32 * (row_height + ROW_GAP_PX)) as i32;
        let screen_y = viewport.top_left.y + content_y - scroll_y;
        if let Some(frame) = self.round {
            return frame.row(screen_y, row_height);
        }

        Rectangle::new(
            Point::new(viewport.top_left.x, screen_y),
            Size::new(width, row_height),
        )
    }

    /// Check if a row at the given visual index is visible in the viewport
    fn is_row_visible(&self, visual_index: usize) -> bool {
        let viewport = self.list_viewport;
        let screen_bounds = self.row_screen_bounds(visual_index);

        let row_top = screen_bounds.top_left.y;
        let row_bottom = row_top + screen_bounds.size.height as i32;
        let vp_top = viewport.top_left.y;
        let vp_bottom = vp_top + viewport.size.height as i32;

        row_bottom > vp_top && row_top < vp_bottom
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

    /// Draw the vertical scrollbar when content exceeds viewport
    fn draw_scrollbar<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
    ) -> Result<(), D::Error> {
        if !self.scroll.can_scroll_vertical() {
            return Ok(());
        }
        if let Some(frame) = self.round {
            return frame.draw_scroll_rim(display, &self.scroll);
        }

        // Delegate to the ScrollableContainer's draw which renders scrollbars
        Drawable::draw(&self.scroll, display)
    }
}

// ---------------------------------------------------------------------------
// Page trait
// ---------------------------------------------------------------------------

impl Page for HomePage {
    fn id(&self) -> PageId {
        PageId::Home
    }

    fn title(&self) -> &str {
        "Home"
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        // If alert overlay is active, only handle dismiss
        if self.alert.active {
            if let TouchEvent::Press(point) = event {
                let dismiss_rect = AlertOverlay::dismiss_bounds(self.bounds);
                if dismiss_rect.contains(point.to_point()) {
                    self.alert.dismiss(self.last_timestamp);
                    self.dirty = true;
                }
            }
            // Block all other touches while alert is shown
            return None;
        }

        match event {
            TouchEvent::Press(point) => {
                let pt = point.to_point();

                // Settings gear — immediate action (not in scrollable area)
                if self.settings_touch_bounds.contains(pt) {
                    return Some(Action::NavigateToPage(PageId::Settings));
                }

                // Reset drag tracking
                self.pending_tap_action = None;
                self.press_origin = Some(point);
                self.is_dragging = false;

                // Check if press is in the list viewport area
                let viewport = self.list_viewport;
                if viewport.contains(pt) {
                    // Record which row was pressed (don't navigate yet)
                    for visual_idx in 0..self.row_count {
                        let screen_rect = self.row_screen_bounds(visual_idx);
                        if screen_rect.contains(pt) && self.is_row_visible(visual_idx) {
                            let data_idx = self.sort_order[visual_idx];
                            self.pending_tap_action =
                                Some(Action::NavigateToPage(self.rows[data_idx].trend_page_id()));
                            break;
                        }
                    }

                    // Start tracking drag for scrolling
                    self.scroll.handle_touch(event);
                }

                None
            }
            TouchEvent::Drag(point) => {
                // Check if drag exceeds threshold to distinguish from tap
                if !self.is_dragging
                    && let Some(origin) = self.press_origin
                {
                    let dx = point.x as i32 - origin.x as i32;
                    let dy = point.y as i32 - origin.y as i32;
                    if dx.abs() > DRAG_THRESHOLD_PX || dy.abs() > DRAG_THRESHOLD_PX {
                        self.is_dragging = true;
                        self.pending_tap_action = None;
                    }
                }

                let viewport = self.list_viewport;
                if viewport.contains(point.to_point()) || self.scroll.scroll_offset().y != 0 {
                    self.scroll.handle_touch(event);
                    self.dirty = true;
                }
                None
            }
            TouchEvent::Release(_) => {
                self.scroll.handle_touch(event);

                // If no significant drag occurred, fire the pending tap action
                let action = if !self.is_dragging {
                    self.pending_tap_action.take()
                } else {
                    None
                };

                self.pending_tap_action = None;
                self.press_origin = None;
                self.is_dragging = false;

                action
            }
        }
    }

    fn update(&mut self) {}

    fn on_event(&mut self, event: &PageEvent) -> bool {
        match event {
            PageEvent::SensorUpdate(data) => {
                self.last_timestamp = data.timestamp;
                self.update_rows(data);
                self.recompute_sort_order();
                self.banner.update(&self.rows, self.row_count);
                self.alert
                    .check_trigger(&self.rows, self.row_count, data.timestamp);

                // Update scroll content size in case row_count changed
                let viewport = self.list_viewport;
                let content_height = Self::content_height(viewport, self.row_count);
                self.scroll
                    .set_content_size(Size::new(viewport.size.width, content_height));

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

impl Drawable for HomePage {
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

        // Status banner
        self.banner.draw(display, self.banner_bounds)?;

        // Sensor rows (sorted, with scroll offset, clipped to viewport)
        let mut list_area = display.clipped(&self.list_viewport);
        for visual_idx in 0..self.row_count {
            if !self.is_row_visible(visual_idx) {
                continue;
            }
            let data_idx = self.sort_order[visual_idx];
            let row_rect = self.row_screen_bounds(visual_idx);
            let show_quality_bar = self.round.is_none();
            self.rows[data_idx].draw(
                &mut list_area,
                row_rect,
                self.temperature_unit,
                show_quality_bar,
            )?;
        }

        // Scrollbar indicator
        self.draw_scrollbar(display)?;

        // Alert overlay (drawn last, on top)
        self.alert
            .draw(display, self.bounds, self.temperature_unit)?;

        Ok(())
    }

    fn bounds(&self) -> Rectangle {
        self.bounds
    }

    fn is_dirty(&self) -> bool {
        self.dirty
            || self.banner.dirty
            || self.scroll.is_dirty()
            || self.rows.iter().any(|r| r.dirty)
    }

    fn mark_clean(&mut self) {
        self.dirty = false;
        self.banner.dirty = false;
        self.scroll.mark_clean();
        for row in &mut self.rows {
            row.dirty = false;
        }
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
        self.banner.dirty = true;
        self.scroll.mark_dirty();
        for row in &mut self.rows {
            row.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A CO2 level well inside the Bad band.
    const BAD_CO2_PPM: f32 = 3_000.0;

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

    fn co2_row(page: &HomePage) -> &SensorRow {
        page.rows[..page.row_count]
            .iter()
            .find(|row| row.sensor == SensorType::Co2)
            .expect("the list shows CO2")
    }

    #[test]
    fn a_missing_reading_clears_the_row_and_a_recovered_one_restores_it() {
        let mut page = HomePage::new(DisplayProfile::rectangular(320, 240));
        page.on_event(&reading_with_co2(Some(600.0)));
        assert_eq!(co2_row(&page).latest_value, Some(600.0));

        page.on_event(&reading_with_co2(None));
        assert_eq!(co2_row(&page).latest_value, None);

        page.on_event(&reading_with_co2(Some(650.0)));
        assert_eq!(co2_row(&page).latest_value, Some(650.0));
    }

    #[test]
    fn a_missing_row_sorts_after_rows_with_readings() {
        let mut page = HomePage::new(DisplayProfile::rectangular(320, 240));
        page.on_event(&reading_with_co2(Some(BAD_CO2_PPM)));
        page.on_event(&reading_with_co2(None));

        let last = page.sort_order[page.row_count - 1];
        assert_eq!(page.rows[last].sensor, SensorType::Co2);
    }

    #[test]
    fn the_banner_reports_a_missing_sensor_instead_of_nominal() {
        let mut page = HomePage::new(DisplayProfile::rectangular(320, 240));
        page.on_event(&reading_with_co2(None));
        assert_eq!(page.banner.subtitle().as_str(), "1 sensor missing");

        page.on_event(&reading_with_co2(Some(600.0)));
        assert_eq!(page.banner.subtitle().as_str(), "All sensors nominal");
    }
}
