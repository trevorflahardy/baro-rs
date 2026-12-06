//! Monitor page: the live reading of every sensor, once each.
//!
//! One row per sensor: a dot in the colour of its quality, its name, the
//! reading and the unit. A footer gives the time of the sample on screen, so
//! a stalled sensor task shows as a clock that has stopped.

use core::fmt::Write;

use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use heapless::String;

use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::page::Page;
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::ui::core::{Action, PageEvent, PageId, SensorData, TouchEvent};
use crate::ui::gfx::{CENTERED, Canvas, HAlign, LEFT_MIDDLE, VAlign, fill_circle};
use crate::ui::kit::{Look, draw_header};
use crate::ui::reading::write_reading;
use crate::ui::styling::colors::GRAY;
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_STROKE, LIGHT_GRAY, WHITE};

const PAGE_TITLE: &str = "Monitor";

const SENSOR_COUNT: usize = SensorType::ALL.len();

/// Distance between rows, at the reference panel.
const ROW_PITCH_REF_PX: u32 = 54;
/// Centre of the first row below the header.
const FIRST_ROW_OFFSET_REF_PX: u32 = 22;
/// Width of the table: what fits the glass at its last row.
const TABLE_WIDTH_REF_PX: u32 = 330;
const DOT_RADIUS_REF_PX: u32 = 7;
const DOT_MIN_RADIUS_PX: u32 = 2;
/// From the table's left edge to the sensor name.
const NAME_INSET_REF_PX: u32 = 30;
/// Space between a reading and its unit.
const UNIT_GAP_REF_PX: u32 = 8;
/// Width kept for the unit column, so the readings share a right edge.
const UNIT_COLUMN_REF_PX: u32 = 58;
/// From the last row's centre to the footer's.
const FOOTER_OFFSET_REF_PX: u32 = 48;

const FOOTER_WAITING: &str = "Waiting for readings";

const SECS_PER_MINUTE: u64 = 60;
const SECS_PER_HOUR: u64 = 60 * SECS_PER_MINUTE;
const SECS_PER_DAY: u64 = 24 * SECS_PER_HOUR;

/// Live reading of every sensor.
pub struct MonitorPage {
    look: Look,
    latest: Option<SensorData>,
    dirty: bool,
}

impl MonitorPage {
    pub fn new(profile: DisplayProfile) -> Self {
        Self {
            look: Look::new(profile),
            latest: None,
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
        let y = self.row_center_y(SENSOR_COUNT - 1) + self.look.px(FOOTER_OFFSET_REF_PX) as i32;
        Point::new(self.look.profile.center().x, y)
    }

    /// Left and right edge of the table.
    fn table_span(&self) -> (i32, i32) {
        let width = self.look.px(TABLE_WIDTH_REF_PX) as i32;
        let left = self.look.profile.center().x - width / 2;
        (left, left + width)
    }

    fn draw_row<D: Canvas>(&self, display: &mut D, index: usize, sensor: SensorType) {
        let look = &self.look;
        let type_scale = look.type_scale;
        let (left, right) = self.table_span();
        let y = self.row_center_y(index);
        let value = self
            .latest
            .as_ref()
            .and_then(|data| sensor.value_from(data));

        let dot_radius = look.px(DOT_RADIUS_REF_PX).max(DOT_MIN_RADIUS_PX);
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

    /// "Updated 16:04:31 UTC" for a sample taken at `timestamp`.
    fn footer_text(latest: Option<&SensorData>) -> String<32> {
        let mut text = String::new();
        match latest {
            Some(data) => {
                let second_of_day = data.timestamp % SECS_PER_DAY;
                let _ = write!(
                    text,
                    "Updated {:02}:{:02}:{:02} UTC",
                    second_of_day / SECS_PER_HOUR,
                    second_of_day % SECS_PER_HOUR / SECS_PER_MINUTE,
                    second_of_day % SECS_PER_MINUTE
                );
            }
            None => {
                let _ = text.push_str(FOOTER_WAITING);
            }
        }
        text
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
        let PageEvent::SensorUpdate(data) = event else {
            return false;
        };
        self.latest = Some(*data);
        self.dirty = true;
        true
    }

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        draw_header(display, &self.look, PAGE_TITLE, true);
        for (index, sensor) in SensorType::ALL.iter().enumerate() {
            self.draw_row(display, index, *sensor);
        }
        let footer = Self::footer_text(self.latest.as_ref());
        self.look
            .type_scale
            .caption
            .draw(display, &footer, self.footer_center(), CENTERED, GRAY);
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
    use crate::ui::core::TouchPoint;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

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

    #[test]
    fn the_table_and_footer_fit_inside_the_glass() {
        for profile in PROFILES {
            let page = MonitorPage::new(profile);
            let (left, right) = page.table_span();
            let half_row = page.look.px(ROW_PITCH_REF_PX) as i32 / 2;
            for index in 0..SENSOR_COUNT {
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
            let footer = MonitorPage::footer_text(Some(&sample(None, 0)));
            let center = page.footer_center();
            let half_width = font.text_width(&footer) as i32 / 2;
            let half_height = font.line_height() as i32 / 2;
            for point in [
                Point::new(center.x - half_width, center.y + half_height),
                Point::new(center.x + half_width, center.y + half_height),
            ] {
                assert!(profile.is_visible(point), "{profile:?} footer");
            }
        }
    }

    #[test]
    fn the_footer_gives_the_time_of_the_sample_in_utc() {
        let afternoon = 16 * SECS_PER_HOUR + 4 * SECS_PER_MINUTE + 31;
        let data = sample(Some(600.0), 3 * SECS_PER_DAY + afternoon);
        assert_eq!(
            MonitorPage::footer_text(Some(&data)).as_str(),
            "Updated 16:04:31 UTC"
        );
        assert_eq!(MonitorPage::footer_text(None).as_str(), FOOTER_WAITING);
    }

    #[test]
    fn a_missing_sensor_dims_its_row() {
        let profile = DisplayProfile::ROUND_466;
        let co2_row = SensorType::ALL
            .iter()
            .position(|sensor| *sensor == SensorType::Co2)
            .expect("CO2 is a sensor");
        let dot_color = |co2| {
            let mut page = MonitorPage::new(profile);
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
    fn header_goes_back() {
        let mut page = MonitorPage::new(DisplayProfile::ROUND_466);
        let header = page.look.header_center();
        let press = TouchEvent::Press(TouchPoint::new(header.x as u16, header.y as u16));
        assert_eq!(page.handle_touch(press), Some(Action::GoBack));
    }
}
