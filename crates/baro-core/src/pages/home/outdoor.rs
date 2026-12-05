//! Home page with an overall status and a priority-sorted sensor list.
//!
//! The top of the page says how the air is in two lines: a headline in the
//! colour of the worst reading and one line of detail. Below it is a
//! vertically scrollable list of sensor rows sorted worst-first. Tapping a
//! row navigates to its trend page; tapping the settings dots opens settings.
//!
//! When any sensor reaches `Bad` quality, an alert appears that must be
//! dismissed by hand (with a 5-minute per-sensor cooldown).
//!
//! On round panels every row is as wide as the chord at its height, so the
//! list follows the glass as it scrolls; the scroll position is an arc on the
//! right of the bezel and the settings dots sit in the bottom cap. On
//! rectangular panels the dots sit in the top right corner.

use core::fmt::Write;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use super::status_icon::{draw_status_icon, needs_attention};
use crate::config::TemperatureUnit;
use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::page::Page;
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::ui::core::{
    Action, Drawable, PageEvent, PageId, SensorData, TouchEvent, TouchPoint, Touchable,
};
use crate::ui::gfx::{
    Arc, CENTERED, Canvas, Clip, HAlign, LEFT_MIDDLE, RIGHT_MIDDLE, VAlign, fill_circle,
    fill_rounded_rect, stroke_arc,
};
use crate::ui::kit::{Look, draw_more_dots};
use crate::ui::layouts::scrollable::{ScrollDirection, ScrollableContainer};
use crate::ui::reading::write_reading;
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND, COLOR_STROKE, LIGHT_GRAY, WHITE};

// Sizes at the reference panel (466 px), scaled by `Look::px`.
/// Row of the status headline's centre.
const HEADLINE_CENTER_REF_PX: u32 = 52;
/// Row of the status detail line's centre.
const DETAIL_CENTER_REF_PX: u32 = 86;
/// First row of the sensor list.
const LIST_TOP_REF_PX: u32 = 112;
const ROW_HEIGHT_REF_PX: u32 = 84;
const ROW_GAP_REF_PX: u32 = 8;
/// Clearance between a row and the edge of the glass on a round panel.
const ROUND_EDGE_MARGIN_REF_PX: u32 = 18;
/// Height of the band at the bottom of a round panel that opens settings.
const ROUND_FOOTER_REF_PX: u32 = 86;
/// Padding either side of the list on a rectangular panel.
const RECT_PADDING_REF_PX: u32 = 12;
/// Size of the settings target in a rectangular panel's top right corner.
const RECT_SETTINGS_REF_PX: u32 = 116;
/// Inset of a row's contents from its ends.
const ROW_PADDING_REF_PX: u32 = 28;
const ROW_ICON_REF_PX: u32 = 18;
const ROW_ICON_GAP_REF_PX: u32 = 16;
const ROW_UNIT_GAP_REF_PX: u32 = 6;
const HEADLINE_ICON_GAP_REF_PX: u32 = 12;
const MORE_DOT_RADIUS_REF_PX: u32 = 5;
const MIN_DOT_RADIUS_PX: u32 = 2;
const MIN_ICON_PX: u32 = 8;

/// The round scroll indicator: an arc centred on 3 o'clock.
const SCROLL_ARC_START_DECIDEGREES: i32 = -250;
const SCROLL_ARC_SWEEP_DECIDEGREES: i32 = 500;
const SCROLL_ARC_INSET_REF_PX: u32 = 5;
const SCROLL_STROKE_REF_PX: u32 = 5;
const MIN_SCROLL_STROKE_PX: u32 = 3;

// The alert card, at the reference panel.
const ALERT_WIDTH_REF_PX: u32 = 330;
const ALERT_HEIGHT_REF_PX: u32 = 260;
const ALERT_CORNER_REF_PX: u32 = 40;
const ALERT_TITLE_OFFSET_REF_PX: i32 = -84;
const ALERT_VALUE_OFFSET_REF_PX: i32 = -22;
const ALERT_BUTTON_OFFSET_REF_PX: i32 = 70;
const ALERT_BUTTON_WIDTH_REF_PX: u32 = 220;
/// 9 mm on the reference panel.
const ALERT_BUTTON_HEIGHT_REF_PX: u32 = 116;
/// The pill drawn inside the dismiss target.
const ALERT_BUTTON_PILL_HEIGHT_REF_PX: u32 = 68;
const ALERT_DISMISS_LABEL: &str = "Dismiss";

/// Maximum number of sensors the home page can display
const MAX_HOME_SENSORS: usize = 8;

/// Seconds before a dismissed alert can re-trigger for the same sensor
const ALERT_COOLDOWN_SECS: u64 = 300;

/// Movement beyond which a press becomes a scroll instead of a tap.
const DRAG_THRESHOLD_PX: i32 = 8;

/// Sensors shown on the home page in default order
const DEFAULT_SENSORS: [SensorType; 5] = [
    SensorType::Temperature,
    SensorType::Humidity,
    SensorType::Co2,
    SensorType::Lux,
    SensorType::Pressure,
];

/// The value and unit a sensor shows, converted to the user's units.
fn shown_reading(
    sensor: SensorType,
    value: Option<f32>,
    temperature_unit: TemperatureUnit,
) -> (Option<f32>, &'static str) {
    if sensor == SensorType::Temperature {
        (
            value.map(|celsius| temperature_unit.convert(celsius)),
            temperature_unit.unit_label(),
        )
    } else {
        (value, sensor.unit())
    }
}

/// A single sensor row on the home page.
struct SensorRow {
    sensor: SensorType,
    quality: QualityLevel,
    /// `None` until the first reading and whenever the sensor is missing.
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

    /// Record the latest reading; `None` marks the sensor as missing.
    fn update_value(&mut self, value: Option<f32>) {
        let new_quality = value.map_or(self.quality, |v| QualityLevel::assess(self.sensor, v));
        if new_quality != self.quality || self.latest_value != value {
            self.dirty = true;
        }
        self.quality = new_quality;
        self.latest_value = value;
    }

    /// Worst readings first; rows with no reading sort last.
    fn sort_key(&self) -> u8 {
        match self.latest_value {
            Some(_) => self.quality.sort_key(),
            None => u8::MAX,
        }
    }

    fn trend_page_id(&self) -> PageId {
        match self.sensor {
            SensorType::Temperature => PageId::TrendTemperature,
            SensorType::Humidity => PageId::TrendHumidity,
            SensorType::Co2 => PageId::TrendCo2,
            SensorType::Lux => PageId::TrendLux,
            SensorType::Pressure => PageId::TrendPressure,
        }
    }

    /// Draw the row as a pill: mark and name on the left, reading on the right.
    fn draw<D: Canvas>(
        &self,
        display: &mut D,
        look: &Look,
        bounds: Rectangle,
        temperature_unit: TemperatureUnit,
    ) {
        fill_rounded_rect(display, bounds, bounds.size.height / 2, COLOR_FOREGROUND);

        let fonts = look.type_scale;
        let padding = look.px(ROW_PADDING_REF_PX) as i32;
        let center_y = bounds.center().y;
        let left = bounds.top_left.x + padding;
        let right = bounds.top_left.x + bounds.size.width as i32 - padding;

        let icon = look.px(ROW_ICON_REF_PX).max(MIN_ICON_PX);
        let icon_center = Point::new(left + icon as i32 / 2, center_y);
        match self.latest_value {
            Some(_) => draw_status_icon(display, self.quality, icon_center, icon),
            None => fill_circle(display, icon_center, icon / 2, COLOR_STROKE),
        }

        let (shown, unit) = shown_reading(self.sensor, self.latest_value, temperature_unit);
        let mut text = heapless::String::<16>::new();
        let _ = write_reading(&mut text, shown, self.sensor.log_precision());

        let mut value_right = right;
        if shown.is_some() {
            let baseline = center_y + fonts.title.cap_height_px / 2;
            let unit_width = fonts.caption.draw(
                display,
                unit,
                Point::new(right, baseline),
                (HAlign::Right, VAlign::Baseline),
                LIGHT_GRAY,
            );
            value_right -= unit_width as i32 + look.px(ROW_UNIT_GAP_REF_PX) as i32;
        }
        let value_color = if shown.is_some() { WHITE } else { LIGHT_GRAY };
        let value_width = fonts.title.draw(
            display,
            &text,
            Point::new(value_right, center_y),
            RIGHT_MIDDLE,
            value_color,
        );

        let name_left = left + icon as i32 + look.px(ROW_ICON_GAP_REF_PX) as i32;
        let name_room = value_right - value_width as i32 - name_left;
        let name = if fonts.body.text_width(self.sensor.name()) as i32 <= name_room {
            self.sensor.name()
        } else {
            self.sensor.short_name()
        };
        fonts.body.draw(
            display,
            name,
            Point::new(name_left, center_y),
            LEFT_MIDDLE,
            LIGHT_GRAY,
        );
    }
}

/// Overall status shown above the list: the worst quality among sensors.
struct StatusBanner {
    overall_quality: QualityLevel,
    attention_count: u8,
    /// Sensors with no reading; they cannot count towards the status.
    missing_count: u8,
    dirty: bool,
}

/// `""` for one, `"s"` otherwise.
fn plural_s(count: u8) -> &'static str {
    if count == 1 { "" } else { "s" }
}

impl StatusBanner {
    fn new() -> Self {
        Self {
            overall_quality: QualityLevel::Good,
            attention_count: 0,
            missing_count: 0,
            dirty: true,
        }
    }

    /// The status in a word or two, short enough for the top of a round
    /// panel.
    fn headline(&self) -> &'static str {
        match self.overall_quality {
            QualityLevel::Excellent | QualityLevel::Good => "All good",
            QualityLevel::Poor => "Heads up",
            QualityLevel::Bad => "Critical",
        }
    }

    /// Second line of the status, most urgent fact first.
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

    /// Recompute status from the sensor rows.
    fn update(&mut self, rows: &[SensorRow], row_count: usize) {
        let qualities: heapless::Vec<QualityLevel, MAX_HOME_SENSORS> = rows[..row_count]
            .iter()
            .filter(|r| r.latest_value.is_some())
            .map(|r| r.quality)
            .collect();
        let new_quality = QualityLevel::worst(&qualities);
        let new_count = qualities.iter().filter(|q| needs_attention(**q)).count() as u8;
        let new_missing = (row_count - qualities.len()) as u8;

        if new_quality != self.overall_quality
            || new_count != self.attention_count
            || new_missing != self.missing_count
        {
            self.overall_quality = new_quality;
            self.attention_count = new_count;
            self.missing_count = new_missing;
            self.dirty = true;
        }
    }

    /// Draw the mark and headline as one centred group, the detail below.
    fn draw<D: Canvas>(&self, display: &mut D, look: &Look) {
        let fonts = look.type_scale;
        let center_x = look.profile.center().x;
        let headline = self.headline();
        let color = self.overall_quality.foreground_color();

        let icon = (fonts.title.cap_height_px as u32).max(MIN_ICON_PX);
        let gap = look.px(HEADLINE_ICON_GAP_REF_PX) as i32;
        let text_width = fonts.title.text_width(headline) as i32;
        let group_left = center_x - (icon as i32 + gap + text_width) / 2;
        let headline_y = look.px(HEADLINE_CENTER_REF_PX) as i32;

        let icon_center = Point::new(group_left + icon as i32 / 2, headline_y);
        draw_status_icon(display, self.overall_quality, icon_center, icon);
        fonts.title.draw(
            display,
            headline,
            Point::new(group_left + icon as i32 + gap, headline_y),
            LEFT_MIDDLE,
            color,
        );

        let detail = Point::new(center_x, look.px(DETAIL_CENTER_REF_PX) as i32);
        fonts
            .caption
            .draw(display, &self.subtitle(), detail, CENTERED, LIGHT_GRAY);
    }
}

/// Full-page alert for Bad quality sensors.
struct AlertOverlay {
    active: bool,
    sensor: SensorType,
    value: f32,
    quality: QualityLevel,
    /// Timestamp of the last dismissal per sensor index (0 = never dismissed)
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

    /// The area that dismisses the alert when touched.
    fn dismiss_bounds(look: &Look) -> Rectangle {
        let center = look.profile.center() + Point::new(0, look.offset(ALERT_BUTTON_OFFSET_REF_PX));
        Rectangle::with_center(
            center,
            Size::new(
                look.px(ALERT_BUTTON_WIDTH_REF_PX),
                look.px(ALERT_BUTTON_HEIGHT_REF_PX),
            ),
        )
    }

    /// Check sensor rows for Bad quality and trigger an alert if not in cooldown.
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

    fn dismiss(&mut self, timestamp: u64) {
        if self.active {
            let idx = self.sensor.index();
            if idx < MAX_HOME_SENSORS {
                self.cooldowns[idx] = timestamp;
            }
            self.active = false;
        }
    }

    /// Replace the page with the alert card.
    fn draw<D: Canvas>(
        &self,
        display: &mut D,
        look: &Look,
        temperature_unit: TemperatureUnit,
    ) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        let fonts = look.type_scale;
        let center = look.profile.center();
        let color = self.quality.foreground_color();

        let card = Rectangle::with_center(
            center,
            Size::new(look.px(ALERT_WIDTH_REF_PX), look.px(ALERT_HEIGHT_REF_PX)),
        );
        fill_rounded_rect(
            display,
            card,
            look.px(ALERT_CORNER_REF_PX),
            self.quality.background_color(),
        );

        let mut title = heapless::String::<32>::new();
        let _ = write!(title, "{} is critical", self.sensor.name());
        let title_at = center + Point::new(0, look.offset(ALERT_TITLE_OFFSET_REF_PX));
        fonts
            .strong
            .draw(display, &title, title_at, CENTERED, color);

        let (shown, unit) = shown_reading(self.sensor, Some(self.value), temperature_unit);
        let mut value = heapless::String::<16>::new();
        let _ = write_reading(&mut value, shown, self.sensor.log_precision());
        let gap = look.px(ROW_UNIT_GAP_REF_PX) as i32;
        let value_width = fonts.value.text_width(&value) as i32;
        let unit_width = fonts.body.text_width(unit) as i32;
        let value_left = center.x - (value_width + gap + unit_width) / 2;
        let baseline =
            center.y + look.offset(ALERT_VALUE_OFFSET_REF_PX) + fonts.value.cap_height_px / 2;
        let on_baseline = (HAlign::Left, VAlign::Baseline);
        fonts.value.draw(
            display,
            &value,
            Point::new(value_left, baseline),
            on_baseline,
            WHITE,
        );
        fonts.body.draw(
            display,
            unit,
            Point::new(value_left + value_width + gap, baseline),
            on_baseline,
            LIGHT_GRAY,
        );

        let target = Self::dismiss_bounds(look);
        let pill_height = look.px(ALERT_BUTTON_PILL_HEIGHT_REF_PX);
        let pill =
            Rectangle::with_center(target.center(), Size::new(target.size.width, pill_height));
        fill_rounded_rect(display, pill, pill_height / 2, color);
        fonts.strong.draw(
            display,
            ALERT_DISMISS_LABEL,
            pill.center(),
            CENTERED,
            COLOR_BACKGROUND,
        );
        Ok(())
    }
}

/// Where the fixed parts of the page sit for one panel.
struct HomeLayout {
    list_viewport: Rectangle,
    /// Area that opens settings when touched.
    settings_zone: Rectangle,
    /// Centre of the settings dots.
    settings_dots: Point,
}

impl HomeLayout {
    fn new(look: &Look) -> Self {
        let profile = look.profile;
        let width = profile.width_px() as u32;
        let height = profile.height_px() as i32;
        let list_top = look.px(LIST_TOP_REF_PX) as i32;

        if profile.is_round() {
            let footer = look.px(ROUND_FOOTER_REF_PX) as i32;
            let footer_top = height - footer;
            return Self {
                list_viewport: Rectangle::new(
                    Point::new(0, list_top),
                    Size::new(width, (footer_top - list_top).max(0) as u32),
                ),
                settings_zone: Rectangle::new(
                    Point::new(0, footer_top),
                    Size::new(width, footer as u32),
                ),
                settings_dots: Point::new(profile.center().x, footer_top + footer / 2),
            };
        }

        let zone = look.px(RECT_SETTINGS_REF_PX);
        let zone_left = width as i32 - zone as i32;
        Self {
            list_viewport: Rectangle::new(
                Point::new(0, list_top),
                Size::new(width, (height - list_top).max(0) as u32),
            ),
            settings_zone: Rectangle::new(
                Point::new(zone_left, 0),
                Size::new(zone, (list_top as u32).min(zone)),
            ),
            settings_dots: Point::new(
                zone_left + zone as i32 * 2 / 3,
                look.px(HEADLINE_CENTER_REF_PX) as i32,
            ),
        }
    }
}

/// Home page displaying overall status and a scrollable sensor list.
pub struct HomePage {
    bounds: Rectangle,
    look: Look,
    layout: HomeLayout,
    banner: StatusBanner,
    rows: [SensorRow; MAX_HOME_SENSORS],
    row_count: usize,
    /// Indices into `rows`, sorted worst-first
    sort_order: [usize; MAX_HOME_SENSORS],
    scroll: ScrollableContainer,
    alert: AlertOverlay,
    last_timestamp: u64,
    temperature_unit: TemperatureUnit,
    dirty: bool,
    /// Action to fire on release if the touch stays a tap.
    pending_tap_action: Option<Action>,
    press_origin: Option<TouchPoint>,
    is_dragging: bool,
}

impl HomePage {
    pub fn new(profile: DisplayProfile) -> Self {
        let look = Look::new(profile);
        let layout = HomeLayout::new(&look);
        let row_count = DEFAULT_SENSORS.len();
        let rows = core::array::from_fn(|index| {
            // Slots past `row_count` are never shown.
            SensorRow::new(
                DEFAULT_SENSORS
                    .get(index)
                    .copied()
                    .unwrap_or(SensorType::Temperature),
            )
        });

        let viewport = layout.list_viewport;
        let scroll = ScrollableContainer::new(
            viewport,
            Size::new(viewport.size.width, Self::content_height(&look, row_count)),
            ScrollDirection::Vertical,
        );

        Self {
            bounds: profile.bounds(),
            look,
            layout,
            banner: StatusBanner::new(),
            rows,
            row_count,
            sort_order: core::array::from_fn(|index| index),
            scroll,
            alert: AlertOverlay::new(),
            last_timestamp: 0,
            temperature_unit: TemperatureUnit::default(),
            dirty: true,
            pending_tap_action: None,
            press_origin: None,
            is_dragging: false,
        }
    }

    pub fn init(&mut self) {
        self.dirty = true;
    }

    /// Populate rows from the background data store's latest values.
    pub fn load_from_store(&mut self, store: &SensorDataStore) {
        if let Some(data) = store.latest() {
            self.last_timestamp = data.timestamp;
            self.update_rows(data);
            self.recompute_sort_order();
            self.banner.update(&self.rows, self.row_count);
            self.dirty = true;
        }
    }

    fn row_height(look: &Look) -> u32 {
        look.px(ROW_HEIGHT_REF_PX)
    }

    fn row_pitch(look: &Look) -> u32 {
        Self::row_height(look) + look.px(ROW_GAP_REF_PX)
    }

    /// Height of the whole list, scrolled or not.
    fn content_height(look: &Look, row_count: usize) -> u32 {
        (row_count as u32 * Self::row_pitch(look)).saturating_sub(look.px(ROW_GAP_REF_PX))
    }

    fn update_rows(&mut self, data: &SensorData) {
        for row in &mut self.rows[..self.row_count] {
            row.update_value(row.sensor.value_from(data));
        }
    }

    /// Recompute sort order: worst quality first, missing sensors last.
    fn recompute_sort_order(&mut self) {
        for i in 0..self.row_count {
            self.sort_order[i] = i;
        }
        // Insertion sort: stable and the list is tiny.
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

    /// Screen-space bounds of the row at `visual_index`, after scrolling.
    ///
    /// On a round panel the row is as wide as the glass at its height.
    fn row_screen_bounds(&self, visual_index: usize) -> Rectangle {
        let look = &self.look;
        let viewport = self.layout.list_viewport;
        let height = Self::row_height(look);
        let content_y = (visual_index as u32 * Self::row_pitch(look)) as i32;
        let screen_y = viewport.top_left.y + content_y - self.scroll.scroll_offset().y;

        if look.profile.is_round() {
            let margin = look.px(ROUND_EDGE_MARGIN_REF_PX);
            return look.profile.safe_band(screen_y, height, margin);
        }
        let padding = look.px(RECT_PADDING_REF_PX);
        Rectangle::new(
            Point::new(viewport.top_left.x + padding as i32, screen_y),
            Size::new(viewport.size.width.saturating_sub(2 * padding), height),
        )
    }

    fn is_row_visible(&self, visual_index: usize) -> bool {
        let viewport = self.layout.list_viewport;
        let row = self.row_screen_bounds(visual_index);
        let row_top = row.top_left.y;
        let row_bottom = row_top + row.size.height as i32;
        let viewport_top = viewport.top_left.y;
        let viewport_bottom = viewport_top + viewport.size.height as i32;
        row_bottom > viewport_top && row_top < viewport_bottom
    }

    /// Scroll position: an arc on the bezel, or a bar on a flat edge.
    fn draw_scroll_indicator<D: Canvas>(&self, display: &mut D) {
        let Some((start, length)) = self.scroll.vertical_thumb() else {
            return;
        };
        let look = &self.look;
        let stroke = look.px(SCROLL_STROKE_REF_PX).max(MIN_SCROLL_STROKE_PX);

        if look.profile.is_round() {
            let track = Arc {
                center: look.profile.center(),
                outer_radius_px: (look.profile.diameter_px() / 2)
                    .saturating_sub(look.px(SCROLL_ARC_INSET_REF_PX)),
                thickness_px: stroke,
                start_decidegrees: SCROLL_ARC_START_DECIDEGREES,
                sweep_decidegrees: SCROLL_ARC_SWEEP_DECIDEGREES,
            };
            let sweep = SCROLL_ARC_SWEEP_DECIDEGREES as f32;
            let thumb = Arc {
                start_decidegrees: SCROLL_ARC_START_DECIDEGREES + (sweep * start) as i32,
                sweep_decidegrees: (sweep * length) as i32,
                ..track
            };
            stroke_arc(display, &track, COLOR_STROKE);
            stroke_arc(display, &thumb, LIGHT_GRAY);
            return;
        }

        let viewport = self.layout.list_viewport;
        let track_height = viewport.size.height as f32;
        let thumb = Rectangle::new(
            Point::new(
                viewport.top_left.x + viewport.size.width as i32 - stroke as i32 - 1,
                viewport.top_left.y + (track_height * start) as i32,
            ),
            Size::new(stroke, (track_height * length) as u32),
        );
        fill_rounded_rect(display, thumb, stroke / 2, COLOR_STROKE);
    }

    fn draw_settings_dots<D: Canvas>(&self, display: &mut D, color: Rgb565) {
        let radius = self.look.px(MORE_DOT_RADIUS_REF_PX).max(MIN_DOT_RADIUS_PX);
        draw_more_dots(display, self.layout.settings_dots, radius, color);
    }
}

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
        // While an alert shows, touch can only dismiss it.
        if self.alert.active {
            if let TouchEvent::Press(point) = event
                && AlertOverlay::dismiss_bounds(&self.look).contains(point.to_point())
            {
                self.alert.dismiss(self.last_timestamp);
                self.dirty = true;
            }
            return None;
        }

        let viewport = self.layout.list_viewport;
        match event {
            TouchEvent::Press(point) => {
                let pt = point.to_point();

                // Settings navigates immediately; it is not scrollable.
                if self.layout.settings_zone.contains(pt) {
                    return Some(Action::NavigateToPage(PageId::Settings));
                }

                self.pending_tap_action = None;
                self.press_origin = Some(point);
                self.is_dragging = false;

                if viewport.contains(pt) {
                    // A row tap is deferred until release so a drag can
                    // still turn into a scroll.
                    self.pending_tap_action = (0..self.row_count)
                        .find(|index| {
                            self.is_row_visible(*index)
                                && self.row_screen_bounds(*index).contains(pt)
                        })
                        .map(|index| {
                            let row = &self.rows[self.sort_order[index]];
                            Action::NavigateToPage(row.trend_page_id())
                        });
                    self.scroll.handle_touch(event);
                }
                None
            }
            TouchEvent::Drag(point) => {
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

                if viewport.contains(point.to_point()) || self.scroll.scroll_offset().y != 0 {
                    self.scroll.handle_touch(event);
                    self.dirty = true;
                }
                None
            }
            TouchEvent::Release(_) => {
                self.scroll.handle_touch(event);

                let action = if self.is_dragging {
                    None
                } else {
                    self.pending_tap_action.take()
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

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        if self.alert.active {
            return self.alert.draw(display, &self.look, self.temperature_unit);
        }

        display.clear(COLOR_BACKGROUND)?;
        self.banner.draw(display, &self.look);
        self.draw_settings_dots(display, LIGHT_GRAY);

        let mut list_area = Clip::new(display, self.layout.list_viewport);
        for visual_index in 0..self.row_count {
            if !self.is_row_visible(visual_index) {
                continue;
            }
            let row = &self.rows[self.sort_order[visual_index]];
            row.draw(
                &mut list_area,
                &self.look,
                self.row_screen_bounds(visual_index),
                self.temperature_unit,
            );
        }

        self.draw_scroll_indicator(display);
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

    /// CO2 concentration high enough to be assessed as [`QualityLevel::Bad`].
    const BAD_CO2_PPM: f32 = 3_000.0;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

    fn reading_at(co2: Option<f32>, timestamp: u64) -> PageEvent {
        PageEvent::SensorUpdate(SensorData {
            temperature: Some(21.0),
            humidity: Some(45.0),
            co2,
            lux: Some(300.0),
            pressure: Some(1013.0),
            timestamp,
        })
    }

    fn reading_with_co2(co2: Option<f32>) -> PageEvent {
        reading_at(co2, 0)
    }

    fn co2_row(page: &HomePage) -> &SensorRow {
        page.rows[..page.row_count]
            .iter()
            .find(|row| row.sensor == SensorType::Co2)
            .expect("the list shows CO2")
    }

    fn touch(point: Point) -> TouchPoint {
        TouchPoint {
            x: point.x as u16,
            y: point.y as u16,
        }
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

        // The last quality CO2 had was Bad, which would otherwise sort first.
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

    #[test]
    fn the_headline_follows_the_worst_reading() {
        let mut page = HomePage::new(DisplayProfile::ROUND_466);
        page.on_event(&reading_with_co2(Some(600.0)));
        assert_eq!(page.banner.headline(), "All good");

        page.on_event(&reading_at(Some(BAD_CO2_PPM), ALERT_COOLDOWN_SECS));
        assert_eq!(page.banner.headline(), "Critical");
        assert_eq!(page.banner.subtitle().as_str(), "1 sensor needs attention");
    }

    #[test]
    fn rows_stay_on_the_glass_and_clear_the_status_and_settings() {
        for profile in PROFILES {
            let page = HomePage::new(profile);
            let viewport = page.layout.list_viewport;
            assert!(
                viewport
                    .intersection(&page.layout.settings_zone)
                    .is_zero_sized()
            );

            for index in 0..page.row_count {
                let row = page.row_screen_bounds(index);
                let visible = row.intersection(&viewport);
                let Some(bottom_right) = visible.bottom_right() else {
                    continue;
                };
                for corner in [
                    visible.top_left,
                    Point::new(bottom_right.x, visible.top_left.y),
                    Point::new(visible.top_left.x, bottom_right.y),
                    bottom_right,
                ] {
                    assert!(profile.is_visible(corner), "{profile:?} row {index}");
                }
            }
        }
    }

    #[test]
    fn a_tap_on_a_row_opens_its_trend_on_release() {
        for profile in PROFILES {
            let mut page = HomePage::new(profile);
            page.on_event(&reading_with_co2(Some(600.0)));
            let first = page.rows[page.sort_order[0]].trend_page_id();
            let point = touch(page.row_screen_bounds(0).center());

            assert_eq!(page.handle_touch(TouchEvent::Press(point)), None);
            assert_eq!(
                page.handle_touch(TouchEvent::Release(point)),
                Some(Action::NavigateToPage(first))
            );
        }
    }

    #[test]
    fn dragging_the_list_scrolls_instead_of_opening_a_trend() {
        let mut page = HomePage::new(DisplayProfile::ROUND_466);
        page.on_event(&reading_with_co2(Some(600.0)));
        let start = page.row_screen_bounds(1).center();
        let end = start - Point::new(0, 4 * DRAG_THRESHOLD_PX);

        page.handle_touch(TouchEvent::Press(touch(start)));
        page.handle_touch(TouchEvent::Drag(touch(end)));
        assert_eq!(page.handle_touch(TouchEvent::Release(touch(end))), None);
        assert!(page.scroll.scroll_offset().y > 0);
    }

    #[test]
    fn the_settings_dots_open_settings() {
        for profile in PROFILES {
            let mut page = HomePage::new(profile);
            let dots = touch(page.layout.settings_dots);
            assert_eq!(
                page.handle_touch(TouchEvent::Press(dots)),
                Some(Action::NavigateToPage(PageId::Settings))
            );
        }
    }

    #[test]
    fn a_critical_reading_raises_an_alert_that_dismisses_with_a_cooldown() {
        let mut page = HomePage::new(DisplayProfile::ROUND_466);
        page.on_event(&reading_at(Some(BAD_CO2_PPM), ALERT_COOLDOWN_SECS));
        assert!(page.alert.active);

        let button = touch(AlertOverlay::dismiss_bounds(&page.look).center());
        assert_eq!(page.handle_touch(TouchEvent::Press(button)), None);
        assert!(!page.alert.active);

        page.on_event(&reading_at(Some(BAD_CO2_PPM), ALERT_COOLDOWN_SECS + 1));
        assert!(!page.alert.active, "still cooling down");

        page.on_event(&reading_at(Some(BAD_CO2_PPM), 2 * ALERT_COOLDOWN_SECS));
        assert!(page.alert.active);
    }

    #[test]
    fn the_dismiss_target_is_finger_sized_on_the_amoled() {
        /// 9 mm on the 466 px, 36.35 mm panel.
        const MIN_TOUCH_PX: u32 = 116;
        let target = AlertOverlay::dismiss_bounds(&Look::new(DisplayProfile::ROUND_466));
        assert!(target.size.width >= MIN_TOUCH_PX && target.size.height >= MIN_TOUCH_PX);
    }
}
