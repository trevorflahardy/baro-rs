//! Diagnostics page: what the device measures and what it knows about itself.
//!
//! The page shows one section at a time, each a short table that fits the
//! glass: the live sensor readings, motion, the device, the I2C bus, storage
//! and network, performance, and the last panic. Pressing anywhere below the
//! header steps to the next section; dots at the bottom show which one is on
//! screen. The header goes back.

use core::fmt::Write;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use heapless::{String, Vec};

use super::rows::{
    MotionRow, ROWS_PER_SECTION, Rows, Tone, device_rows, links_rows, motion_rows,
    performance_rows, wrap, write_clock,
};
use super::section::Section;
use crate::diagnostics::{DeviceStatus, EARLIEST_PLAUSIBLE_UNIX_SECS, I2cDevicePresence};
use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::page::Page;
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::ui::core::{Action, PageEvent, PageId, SensorData, TouchEvent};
use crate::ui::gfx::{CENTERED, Canvas, HAlign, LEFT_MIDDLE, RIGHT_MIDDLE, VAlign, fill_circle};
use crate::ui::kit::{Look, draw_header};
use crate::ui::reading::write_reading;
use crate::ui::styling::colors::{COLOR_BAD_FOREGROUND, COLOR_GOOD_FOREGROUND, GRAY};
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_STROKE, LIGHT_GRAY, WHITE};

const PAGE_TITLE: &str = "Diagnostics";

/// Distance between rows, at the reference panel.
const ROW_PITCH_REF_PX: u32 = 54;
/// Centre of the first row below the header.
const FIRST_ROW_OFFSET_REF_PX: u32 = 22;
/// Width of the table: what fits the glass at its last row.
const TABLE_WIDTH_REF_PX: u32 = 356;
const DOT_RADIUS_REF_PX: u32 = 7;
const DOT_MIN_RADIUS_PX: u32 = 2;
/// From the table's left edge to the sensor name.
const NAME_INSET_REF_PX: u32 = 30;
/// Space between a reading and its unit.
const UNIT_GAP_REF_PX: u32 = 8;
/// Width kept for the unit column, so the readings share a right edge.
const UNIT_COLUMN_REF_PX: u32 = 58;
/// From the last row's centre to the footer's.
const FOOTER_OFFSET_REF_PX: u32 = 44;
/// From the footer's centre to the pager dots'.
const PAGER_OFFSET_REF_PX: u32 = 32;
const PAGER_PITCH_REF_PX: u32 = 22;
const PAGER_DOT_REF_PX: u32 = 4;
const PAGER_SELECTED_DOT_REF_PX: u32 = 6;
const PAGER_MIN_DOT_PX: u32 = 1;

/// Columns of the I2C device grid.
const BUS_COLUMNS: usize = 2;
/// Devices the I2C grid has room for.
const BUS_CAPACITY: usize = BUS_COLUMNS * ROWS_PER_SECTION;

/// Width of each value column of the motion table: what holds the widest
/// reading the sensor can give.
const MOTION_COLUMN_REF_PX: u32 = 150;
/// Row of the motion table's column captions; the axes follow it.
const MOTION_CAPTION_ROW: usize = 0;
const MOTION_ACCELERATION_CAPTION: &str = "Accel g";
const MOTION_ANGULAR_RATE_CAPTION: &str = "Gyro dps";

/// Lines the panic message is wrapped into.
const PANIC_LINES: usize = 8;

const SENSORS_WAITING: &str = "Sensors, no reading yet";
const BUS_NOT_SCANNED: &str = "Not scanned";
const NO_PANIC: &str = "None recorded";

type FooterText = String<32>;

/// Live sensor readings and device state, one section at a time.
pub struct DiagnosticsPage {
    look: Look,
    latest: Option<SensorData>,
    status: DeviceStatus,
    section: Section,
    dirty: bool,
}

impl DiagnosticsPage {
    /// Sections the page steps through.
    pub const SECTION_COUNT: usize = Section::ALL.len();

    pub fn new(profile: DisplayProfile) -> Self {
        Self {
            look: Look::new(profile),
            latest: None,
            status: DeviceStatus::unknown(),
            section: Section::Sensors,
            dirty: true,
        }
    }

    /// Show the most recent reading the store holds.
    pub fn load_from_store(&mut self, store: &SensorDataStore) {
        self.latest = store.latest().copied();
        self.dirty = true;
    }

    fn row_center_y(&self, index: usize) -> i32 {
        let first = self.look.content_top() + self.look.px(FIRST_ROW_OFFSET_REF_PX) as i32;
        first + (index as u32 * self.look.px(ROW_PITCH_REF_PX)) as i32
    }

    fn footer_center(&self) -> Point {
        let y = self.row_center_y(ROWS_PER_SECTION - 1) + self.look.px(FOOTER_OFFSET_REF_PX) as i32;
        Point::new(self.look.profile.center().x, y)
    }

    fn pager_dot_center(&self, index: usize) -> Point {
        let footer = self.footer_center();
        let pitch = self.look.px(PAGER_PITCH_REF_PX) as i32;
        let steps_from_middle = 2 * index as i32 - (Section::ALL.len() as i32 - 1);
        Point::new(
            footer.x + steps_from_middle * pitch / 2,
            footer.y + self.look.px(PAGER_OFFSET_REF_PX) as i32,
        )
    }

    /// Left and right edge of the table.
    fn table_span(&self) -> (i32, i32) {
        let width = self.look.px(TABLE_WIDTH_REF_PX) as i32;
        let left = self.look.profile.center().x - width / 2;
        (left, left + width)
    }

    fn dot_radius(&self) -> u32 {
        self.look.px(DOT_RADIUS_REF_PX).max(DOT_MIN_RADIUS_PX)
    }

    fn draw_sensor_row<D: Canvas>(&self, display: &mut D, index: usize, sensor: SensorType) {
        let look = &self.look;
        let type_scale = look.type_scale;
        let (left, right) = self.table_span();
        let y = self.row_center_y(index);
        let value = self
            .latest
            .as_ref()
            .and_then(|data| sensor.value_from(data));

        let dot_radius = self.dot_radius();
        let dot_color = value.map_or(COLOR_STROKE, |value| {
            QualityLevel::assess(sensor, value).foreground_color()
        });
        let dot = Point::new(left + dot_radius as i32, y);
        fill_circle(display, dot, dot_radius, dot_color);

        let (name_color, value_color) = if value.is_some() {
            (LIGHT_GRAY, WHITE)
        } else {
            (GRAY, GRAY)
        };
        let name_at = Point::new(left + look.px(NAME_INSET_REF_PX) as i32, y);
        type_scale
            .body
            .draw(display, sensor.name(), name_at, LEFT_MIDDLE, name_color);

        // The reading and its unit share a baseline; the readings share a
        // right edge.
        let value_font = type_scale.gauge;
        let baseline = y + value_font.cap_height_px / 2;
        let unit_left = right - look.px(UNIT_COLUMN_REF_PX) as i32;
        let mut text = String::<16>::new();
        let _ = write_reading(&mut text, value, sensor.log_precision());
        value_font.draw(
            display,
            &text,
            Point::new(unit_left - look.px(UNIT_GAP_REF_PX) as i32, baseline),
            (HAlign::Right, VAlign::Baseline),
            value_color,
        );
        if value.is_some() {
            type_scale.caption.draw(
                display,
                sensor.unit(),
                Point::new(unit_left, baseline),
                (HAlign::Left, VAlign::Baseline),
                LIGHT_GRAY,
            );
        }
    }

    fn draw_sensors<D: Canvas>(&self, display: &mut D) {
        for (index, sensor) in SensorType::ALL.iter().enumerate() {
            self.draw_sensor_row(display, index, *sensor);
        }
    }

    /// Right edge of the acceleration and of the angular-rate column.
    fn motion_column_edges(&self) -> [i32; 2] {
        let (_, right) = self.table_span();
        [right - self.look.px(MOTION_COLUMN_REF_PX) as i32, right]
    }

    fn draw_motion_row<D: Canvas>(&self, display: &mut D, index: usize, row: &MotionRow) {
        let type_scale = self.look.type_scale;
        let (left, _) = self.table_span();
        let y = self.row_center_y(index);
        let color = Self::tone_color(row.tone);
        type_scale.body.draw(
            display,
            row.axis,
            Point::new(left, y),
            LEFT_MIDDLE,
            LIGHT_GRAY,
        );
        let values = [&row.acceleration, &row.angular_rate];
        for (value, right) in values.into_iter().zip(self.motion_column_edges()) {
            type_scale
                .gauge
                .draw(display, value, Point::new(right, y), RIGHT_MIDDLE, color);
        }
    }

    /// One row per axis, with the acceleration and the angular rate in two
    /// columns that share a right edge with their caption.
    fn draw_motion<D: Canvas>(&self, display: &mut D) {
        let captions = [MOTION_ACCELERATION_CAPTION, MOTION_ANGULAR_RATE_CAPTION];
        let caption_y = self.row_center_y(MOTION_CAPTION_ROW);
        for (caption, right) in captions.into_iter().zip(self.motion_column_edges()) {
            let at = Point::new(right, caption_y);
            self.look
                .type_scale
                .caption
                .draw(display, caption, at, RIGHT_MIDDLE, LIGHT_GRAY);
        }
        let rows = motion_rows(self.status.motion.as_ref());
        for (index, row) in rows.iter().enumerate() {
            self.draw_motion_row(display, MOTION_CAPTION_ROW + 1 + index, row);
        }
    }

    /// Whether `status` is a reason to draw the section on screen again.
    ///
    /// Motion is reported far more often than the rest, and only its own
    /// section follows it. Frame timing changes with every frame drawn, so a
    /// section that followed it would draw without end; the timing shown is
    /// brought up to date when anything else changes.
    fn shows_change(&self, status: &DeviceStatus) -> bool {
        if self.section == Section::Motion {
            return self.status.motion != status.motion;
        }
        let apart_from_motion_and_frames = DeviceStatus {
            motion: self.status.motion,
            frames: self.status.frames,
            ..status.clone()
        };
        self.status != apart_from_motion_and_frames
    }

    const fn tone_color(tone: Tone) -> Rgb565 {
        match tone {
            Tone::Normal => WHITE,
            Tone::Fault => COLOR_BAD_FOREGROUND,
            Tone::Missing => GRAY,
        }
    }

    /// A label at the table's left edge and its value at the right.
    fn draw_rows<D: Canvas>(&self, display: &mut D, rows: &Rows) {
        let type_scale = self.look.type_scale;
        let (left, right) = self.table_span();
        for (index, row) in rows.iter().enumerate() {
            let y = self.row_center_y(index);
            let label_at = Point::new(left, y);
            type_scale
                .caption
                .draw(display, row.label, label_at, LEFT_MIDDLE, LIGHT_GRAY);
            type_scale.body.draw(
                display,
                &row.value,
                Point::new(right, y),
                RIGHT_MIDDLE,
                Self::tone_color(row.tone),
            );
        }
    }

    /// Left edge and row of cell `index` of the I2C device grid, which fills
    /// column by column.
    fn bus_cell(&self, index: usize) -> (i32, usize) {
        let (left, right) = self.table_span();
        let column = index / ROWS_PER_SECTION;
        let column_width = (right - left) / BUS_COLUMNS as i32;
        (
            left + column as i32 * column_width,
            index % ROWS_PER_SECTION,
        )
    }

    fn draw_bus_device<D: Canvas>(
        &self,
        display: &mut D,
        index: usize,
        device: &I2cDevicePresence,
    ) {
        let (left, row) = self.bus_cell(index);
        let y = self.row_center_y(row);
        let dot_radius = self.dot_radius();
        let (dot_color, name_color) = if device.present {
            (COLOR_GOOD_FOREGROUND, WHITE)
        } else {
            (COLOR_BAD_FOREGROUND, COLOR_BAD_FOREGROUND)
        };
        fill_circle(
            display,
            Point::new(left + dot_radius as i32, y),
            dot_radius,
            dot_color,
        );
        let name_at = Point::new(left + self.look.px(NAME_INSET_REF_PX) as i32, y);
        self.look
            .type_scale
            .caption
            .draw(display, device.name, name_at, LEFT_MIDDLE, name_color);
    }

    /// A dot per expected device: green when it answered the boot scan, red
    /// with a red name when it did not.
    fn draw_bus<D: Canvas>(&self, display: &mut D) {
        if self.status.i2c_devices.is_empty() {
            self.draw_message(display, &[BUS_NOT_SCANNED], GRAY);
            return;
        }
        for (index, device) in self
            .status
            .i2c_devices
            .iter()
            .enumerate()
            .take(BUS_CAPACITY)
        {
            self.draw_bus_device(display, index, device);
        }
    }

    /// Lines of text centred in the table's area.
    fn draw_message<D: Canvas>(&self, display: &mut D, lines: &[&str], color: Rgb565) {
        let font = self.look.type_scale.caption;
        let pitch = font.line_height() as i32;
        let top = self.row_center_y(0);
        let bottom = self.row_center_y(ROWS_PER_SECTION - 1);
        let first = (top + bottom) / 2 - (lines.len() as i32 - 1) * pitch / 2;
        let x = self.look.profile.center().x;
        for (index, line) in lines.iter().enumerate() {
            let at = Point::new(x, first + index as i32 * pitch);
            font.draw(display, line, at, CENTERED, color);
        }
    }

    fn draw_last_panic<D: Canvas>(&self, display: &mut D) {
        let Some(message) = &self.status.last_panic else {
            self.draw_message(display, &[NO_PANIC], GRAY);
            return;
        };
        let (left, right) = self.table_span();
        let font = self.look.type_scale.caption;
        let lines: Vec<&str, PANIC_LINES> = wrap(message, font, (right - left) as u32);
        self.draw_message(display, &lines, COLOR_BAD_FOREGROUND);
    }

    /// Name of the section on screen. The sensor section adds the time of
    /// the sample shown, so a stalled sensor task is a clock that stopped.
    fn footer_text(&self) -> FooterText {
        let mut text = FooterText::new();
        match (self.section, self.latest.as_ref()) {
            (Section::Sensors, Some(data))
                if data.timestamp < u64::from(EARLIEST_PLAUSIBLE_UNIX_SECS) =>
            {
                // No clock: the sample's time is seconds since boot.
                let _ = write!(
                    text,
                    "{} at {} s, no clock",
                    Section::Sensors.title(),
                    data.timestamp
                );
            }
            (Section::Sensors, Some(data)) => {
                let _ = write!(text, "{} at ", Section::Sensors.title());
                let _ = write_clock(&mut text, data.timestamp);
                let _ = text.push_str(" UTC");
            }
            (Section::Sensors, None) => {
                let _ = text.push_str(SENSORS_WAITING);
            }
            (section, _) => {
                let _ = text.push_str(section.title());
            }
        }
        text
    }

    fn draw_footer<D: Canvas>(&self, display: &mut D) {
        let look = &self.look;
        look.type_scale.caption.draw(
            display,
            &self.footer_text(),
            self.footer_center(),
            CENTERED,
            GRAY,
        );
        let dot = look.px(PAGER_DOT_REF_PX).max(PAGER_MIN_DOT_PX);
        let selected_dot = look.px(PAGER_SELECTED_DOT_REF_PX).max(PAGER_MIN_DOT_PX + 1);
        for index in 0..Section::ALL.len() {
            let (radius, color) = if index == self.section.index() {
                (selected_dot, WHITE)
            } else {
                (dot, GRAY)
            };
            fill_circle(display, self.pager_dot_center(index), radius, color);
        }
    }
}

impl Page for DiagnosticsPage {
    fn id(&self) -> PageId {
        PageId::Diagnostics
    }

    fn title(&self) -> &str {
        PAGE_TITLE
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        let TouchEvent::Press(point) = event else {
            return None;
        };
        if self.look.header_zone().contains(point.to_point()) {
            return Some(Action::GoBack);
        }
        self.section = self.section.next();
        self.dirty = true;
        None
    }

    fn update(&mut self) {}

    fn on_event(&mut self, event: &PageEvent) -> bool {
        match event {
            PageEvent::SensorUpdate(data) => self.latest = Some(*data),
            PageEvent::DeviceStatus(status) => {
                let shows_change = self.shows_change(status);
                self.status = (**status).clone();
                if !shows_change {
                    return false;
                }
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        draw_header(display, &self.look, PAGE_TITLE, true);
        match self.section {
            Section::Sensors => self.draw_sensors(display),
            Section::Motion => self.draw_motion(display),
            Section::Device => self.draw_rows(display, &device_rows(&self.status)),
            Section::Bus => self.draw_bus(display),
            Section::Links => self.draw_rows(display, &links_rows(&self.status)),
            Section::Performance => self.draw_rows(display, &performance_rows(&self.status)),
            Section::LastPanic => self.draw_last_panic(display),
        }
        self.draw_footer(display);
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
    use crate::diagnostics::{
        FrameReport, FrameSample, FrameSummary, HeapUsage, MAX_I2C_DEVICES, MotionReading,
        PanicMessage, ResetCause, SdCardState, SensorCount, TimeFix, TimeSource, WifiLink,
    };
    use crate::framebuffer::FrameBuffer;
    use crate::power::BatteryStatus;
    use crate::ui::core::TouchPoint;

    extern crate alloc;
    use alloc::boxed::Box;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

    const SECS_PER_HOUR: u64 = 3_600;
    const SECS_PER_DAY: u64 = 24 * SECS_PER_HOUR;

    fn sample(co2: Option<f32>, timestamp: u64) -> SensorData {
        SensorData {
            temperature: Some(21.0),
            humidity: Some(45.0),
            co2,
            lux: Some(300.0),
            pressure: Some(1013.0),
            timestamp,
        }
    }

    /// A status with the widest value each row can plausibly hold.
    fn widest_status() -> DeviceStatus {
        let mut status = DeviceStatus::unknown();
        status.firmware_version = Some("10.20.30");
        status.uptime_secs = Some(999 * SECS_PER_DAY + 23 * SECS_PER_HOUR);
        status.reset_cause = Some(ResetCause::DeepSleep);
        status.battery = BatteryStatus::from_cell_millivolts(4_200);
        status.sensors = Some(SensorCount {
            answering: 5,
            total: 5,
        });
        status.sd_card = Some(SdCardState::StorageFailed);
        status.wifi = Some(WifiLink::Connected {
            ipv4: Some([192, 168, 100, 200]),
        });
        status.time = Some(TimeFix {
            source: TimeSource::Rtc,
            unix_secs: 1_764_806_400,
            uptime_secs: 0,
        });
        let last = FrameSample {
            draw_micros: 188_000,
            flush_micros: 288_000,
            flushed: Some(Size::new(466, 466)),
        };
        status.frames = Some(FrameReport {
            last,
            interval: Some(FrameSummary {
                frames: 100,
                draw_avg_millis: 188,
                draw_max_millis: 288,
                flush_avg_millis: 288,
                flush_max_millis: 388,
                largest_box: last.flushed,
            }),
        });
        status.heap = Some(HeapUsage {
            used_bytes: 1_000_000,
            free_bytes: 7_400_000,
            internal_free_bytes: 123_456,
        });
        // Both sensors at the negative end of their range.
        status.motion = Some(MotionReading {
            acceleration_g: [-8.0; 3],
            angular_rate_dps: [-1024.0; 3],
        });
        for name in [
            "SHT40", "SCD41", "BH1750", "BMP388", "DS3231", "FT3168", "QMI8658", "PCF85063",
        ] {
            let _ = status.i2c_devices.push(I2cDevicePresence {
                name,
                present: name != "SCD41",
            });
        }
        status
    }

    fn press_below_header(page: &mut DiagnosticsPage) -> Option<Action> {
        let center = page.look.profile.center();
        let point = TouchPoint::new(center.x as u16, center.y as u16);
        page.handle_touch(TouchEvent::Press(point))
    }

    fn show(page: &mut DiagnosticsPage, section: Section) {
        while page.section != section {
            press_below_header(page);
        }
    }

    #[test]
    fn the_table_footer_and_pager_fit_inside_the_glass() {
        for profile in PROFILES {
            let mut page = DiagnosticsPage::new(profile);
            page.on_event(&PageEvent::SensorUpdate(sample(None, 0)));
            let (left, right) = page.table_span();
            let half_row = page.look.px(ROW_PITCH_REF_PX) as i32 / 2;
            for index in 0..ROWS_PER_SECTION {
                let y = page.row_center_y(index);
                for point in [
                    Point::new(left, y - half_row),
                    Point::new(right, y - half_row),
                    Point::new(left, y + half_row),
                    Point::new(right, y + half_row),
                ] {
                    assert!(profile.is_visible(point), "{profile:?} row {index}");
                }
            }

            let font = page.look.type_scale.caption;
            let half_height = font.line_height() as i32 / 2;
            for section in Section::ALL {
                show(&mut page, section);
                let center = page.footer_center();
                let half_width = font.text_width(&page.footer_text()) as i32 / 2;
                for x in [center.x - half_width, center.x + half_width] {
                    let corner = Point::new(x, center.y + half_height);
                    assert!(profile.is_visible(corner), "{profile:?} {section:?}");
                }
            }

            let dot = page.look.px(PAGER_SELECTED_DOT_REF_PX) as i32;
            for index in [0, Section::ALL.len() - 1] {
                let center = page.pager_dot_center(index);
                for offset in [Point::new(-dot, dot), Point::new(dot, dot)] {
                    assert!(profile.is_visible(center + offset), "{profile:?} pager");
                }
            }
        }
    }

    #[test]
    fn labels_and_values_do_not_run_into_each_other() {
        let status = widest_status();
        for profile in PROFILES {
            let page = DiagnosticsPage::new(profile);
            let type_scale = page.look.type_scale;
            let (left, right) = page.table_span();
            for rows in [
                device_rows(&status),
                links_rows(&status),
                performance_rows(&status),
            ] {
                for row in &rows {
                    let used = type_scale.caption.text_width(row.label)
                        + type_scale.body.text_width(&row.value);
                    assert!(
                        used < (right - left) as u32,
                        "{profile:?} {} {}",
                        row.label,
                        row.value
                    );
                }
            }
        }
    }

    #[test]
    fn the_motion_columns_hold_the_widest_reading_and_their_captions() {
        let status = widest_status();
        for profile in PROFILES {
            let page = DiagnosticsPage::new(profile);
            let type_scale = page.look.type_scale;
            let (left, _) = page.table_span();
            let [acceleration_right, angular_rate_right] = page.motion_column_edges();
            let column_width = (angular_rate_right - acceleration_right) as u32;
            let axis_width = type_scale.body.text_width("X") as i32;
            for row in motion_rows(status.motion.as_ref()) {
                let acceleration = type_scale.gauge.text_width(&row.acceleration);
                let angular_rate = type_scale.gauge.text_width(&row.angular_rate);
                assert!(
                    left + axis_width < acceleration_right - acceleration as i32,
                    "{profile:?} acceleration runs into the axis name"
                );
                assert!(angular_rate < column_width, "{profile:?} angular rate");
            }
            let caption = type_scale.caption;
            assert!(
                caption.text_width(MOTION_ACCELERATION_CAPTION) as i32 <= acceleration_right - left
            );
            assert!(caption.text_width(MOTION_ANGULAR_RATE_CAPTION) < column_width);
        }
    }

    #[test]
    fn a_new_motion_reading_redraws_only_the_motion_section() {
        let mut page = DiagnosticsPage::new(DisplayProfile::ROUND_466);
        let mut status = widest_status();
        page.on_event(&PageEvent::DeviceStatus(Box::new(status.clone())));

        status.motion = Some(MotionReading {
            acceleration_g: [0.0, 0.0, 1.0],
            angular_rate_dps: [0.0; 3],
        });
        let moved = PageEvent::DeviceStatus(Box::new(status.clone()));
        for section in Section::ALL {
            show(&mut page, section);
            page.mark_clean();
            page.status.motion = None;
            let redraws = page.on_event(&moved);
            assert_eq!(redraws, section == Section::Motion, "{section:?}");
            assert_eq!(page.is_dirty(), redraws, "{section:?}");
            assert_eq!(page.status.motion, status.motion);
        }

        status.uptime_secs = Some(1);
        let later = PageEvent::DeviceStatus(Box::new(status));
        show(&mut page, Section::Device);
        page.mark_clean();
        assert!(page.on_event(&later));
        show(&mut page, Section::Motion);
        page.mark_clean();
        page.status.uptime_secs = None;
        assert!(!page.on_event(&later), "motion did not change");
    }

    #[test]
    fn the_frame_just_drawn_is_no_reason_to_draw_again() {
        let mut page = DiagnosticsPage::new(DisplayProfile::ROUND_466);
        let mut status = widest_status();
        page.on_event(&PageEvent::DeviceStatus(Box::new(status.clone())));

        let drawn = FrameSample {
            draw_micros: 1,
            flush_micros: 1,
            flushed: None,
        };
        status.frames = Some(FrameReport {
            last: drawn,
            interval: None,
        });
        let after_a_frame = PageEvent::DeviceStatus(Box::new(status.clone()));
        for section in Section::ALL {
            show(&mut page, section);
            page.mark_clean();
            assert!(!page.on_event(&after_a_frame), "{section:?}");
            assert!(!page.is_dirty(), "{section:?}");
        }

        // The next change of anything else shows the newest timing.
        status.uptime_secs = Some(2);
        show(&mut page, Section::Performance);
        page.mark_clean();
        assert!(page.on_event(&PageEvent::DeviceStatus(Box::new(status.clone()))));
        assert_eq!(page.status.frames, status.frames);
    }

    #[test]
    fn i2c_device_names_stay_inside_their_column() {
        let status = widest_status();
        for profile in PROFILES {
            let page = DiagnosticsPage::new(profile);
            let font = page.look.type_scale.caption;
            let (left, right) = page.table_span();
            let column_width = (right - left) / BUS_COLUMNS as i32;
            let inset = page.look.px(NAME_INSET_REF_PX) as i32;
            for device in &status.i2c_devices {
                let width = font.text_width(device.name) as i32;
                assert!(inset + width < column_width, "{profile:?} {}", device.name);
            }
            let (last_left, last_row) = page.bus_cell(BUS_CAPACITY - 1);
            assert!(last_left + column_width <= right);
            assert_eq!(last_row, ROWS_PER_SECTION - 1);
        }
        assert!(MAX_I2C_DEVICES <= BUS_CAPACITY);
    }

    #[test]
    fn the_sensor_footer_gives_the_time_of_the_sample_in_utc() {
        let afternoon = 16 * SECS_PER_HOUR + 4 * 60 + 31;
        let mut page = DiagnosticsPage::new(DisplayProfile::ROUND_466);
        assert_eq!(page.footer_text().as_str(), SENSORS_WAITING);
        let midnight = u64::from(EARLIEST_PLAUSIBLE_UNIX_SECS);
        let data = sample(Some(600.0), midnight + 3 * SECS_PER_DAY + afternoon);
        page.on_event(&PageEvent::SensorUpdate(data));
        assert_eq!(page.footer_text().as_str(), "Sensors at 16:04:31 UTC");
    }

    #[test]
    fn the_sensor_footer_counts_from_boot_when_the_time_is_unknown() {
        let mut page = DiagnosticsPage::new(DisplayProfile::ROUND_466);
        page.on_event(&PageEvent::SensorUpdate(sample(Some(600.0), 270)));
        assert_eq!(page.footer_text().as_str(), "Sensors at 270 s, no clock");
    }

    #[test]
    fn a_missing_sensor_dims_its_row() {
        let profile = DisplayProfile::ROUND_466;
        let co2_row = SensorType::ALL
            .iter()
            .position(|sensor| *sensor == SensorType::Co2)
            .expect("CO2 is a sensor");
        let dot_color = |co2| {
            let mut page = DiagnosticsPage::new(profile);
            page.on_event(&PageEvent::SensorUpdate(sample(co2, 0)));
            let mut canvas = FrameBuffer::new(&profile);
            let _ = page.draw_page(&mut canvas);
            let (left, _) = page.table_span();
            let radius = page.look.px(DOT_RADIUS_REF_PX) as i32;
            canvas.pixel(Point::new(left + radius, page.row_center_y(co2_row)))
        };
        assert_eq!(dot_color(None), COLOR_STROKE);
        assert_ne!(dot_color(Some(600.0)), COLOR_STROKE);
    }

    #[test]
    fn an_absent_i2c_device_is_marked_red() {
        let profile = DisplayProfile::ROUND_466;
        let mut page = DiagnosticsPage::new(profile);
        page.on_event(&PageEvent::DeviceStatus(Box::new(widest_status())));
        show(&mut page, Section::Bus);
        let mut canvas = FrameBuffer::new(&profile);
        let _ = page.draw_page(&mut canvas);

        let dot_of = |index: usize| {
            let (left, row) = page.bus_cell(index);
            let radius = page.dot_radius() as i32;
            canvas.pixel(Point::new(left + radius, page.row_center_y(row)))
        };
        assert_eq!(dot_of(0), COLOR_GOOD_FOREGROUND, "SHT40 answered");
        assert_eq!(dot_of(1), COLOR_BAD_FOREGROUND, "SCD41 did not");
    }

    #[test]
    fn every_section_draws_with_nothing_reported_and_with_everything() {
        let mut panicked = widest_status();
        let mut message = PanicMessage::new();
        while message.push('m').is_ok() {}
        panicked.last_panic = Some(message);

        for profile in PROFILES {
            for status in [DeviceStatus::unknown(), panicked.clone()] {
                let mut page = DiagnosticsPage::new(profile);
                page.on_event(&PageEvent::DeviceStatus(Box::new(status)));
                let mut canvas = FrameBuffer::new(&profile);
                for _ in Section::ALL {
                    assert!(page.draw_page(&mut canvas).is_ok());
                    press_below_header(&mut page);
                }
            }
        }
    }

    #[test]
    fn a_long_panic_message_stays_between_the_header_and_the_footer() {
        let mut status = DeviceStatus::unknown();
        let mut message = PanicMessage::new();
        while message.push('W').is_ok() {}
        status.last_panic = Some(message);

        for profile in PROFILES {
            let page = DiagnosticsPage::new(profile);
            let font = page.look.type_scale.caption;
            let pitch = font.line_height() as i32;
            let top = page.row_center_y(0);
            let bottom = page.row_center_y(ROWS_PER_SECTION - 1);
            let block = (PANIC_LINES as i32 - 1) * pitch + font.line_height() as i32;
            assert!(
                (top + bottom - block) / 2 >= page.look.content_top(),
                "{profile:?}"
            );
            let footer_top = page.footer_center().y - font.line_height() as i32 / 2;
            assert!((top + bottom + block) / 2 <= footer_top, "{profile:?}");
        }
    }

    #[test]
    fn pressing_below_the_header_steps_through_the_sections() {
        let mut page = DiagnosticsPage::new(DisplayProfile::ROUND_466);
        page.mark_clean();
        for expected in Section::ALL.iter().skip(1) {
            assert_eq!(press_below_header(&mut page), None);
            assert_eq!(page.section, *expected);
            assert!(page.is_dirty());
        }
        press_below_header(&mut page);
        assert_eq!(page.section, Section::Sensors);
    }

    #[test]
    fn header_goes_back() {
        let mut page = DiagnosticsPage::new(DisplayProfile::ROUND_466);
        let header = page.look.header_center();
        let press = TouchEvent::Press(TouchPoint::new(header.x as u16, header.y as u16));
        assert_eq!(page.handle_touch(press), Some(Action::GoBack));
        assert_eq!(page.section, Section::Sensors);
    }
}
