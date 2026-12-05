//! Home Grid page — a 2×2 grid of sensor cards with sparklines.
//!
//! Designed for stationary indoor use. Each card shows the sensor name,
//! current value, a quality dot, and a small trend sparkline. Tapping a card
//! navigates to its full TrendPage.
//!
//! On round panels the grid is centred on the glass, each row as wide as the
//! chord over it, with the title above and the settings dots below. On
//! rectangular panels the grid fills the area under the header and the
//! settings dots sit in the header's right corner.

use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::config::TemperatureUnit;
use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::page::Page;
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::ui::core::{Action, PageEvent, PageId, SensorData, TouchEvent};
use crate::ui::gfx::{
    Canvas, CurvePoint, HAlign, LEFT_MIDDLE, SUBPIXELS_PER_PX, VAlign, fill_circle,
    fill_rounded_rect, fill_under_curve, stroke_curve,
};
use crate::ui::kit::{Look, draw_header, draw_more_dots};
use crate::ui::reading::write_reading;
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND, COLOR_STROKE, LIGHT_GRAY, WHITE};

const PAGE_TITLE: &str = "Home";

// Sizes at the reference panel (466 px), scaled by `Look::px`.
/// Gap between cards.
const GRID_GAP_REF_PX: u32 = 10;
/// Height of one card on a round panel.
const ROUND_CARD_HEIGHT_REF_PX: u32 = 132;
/// Clearance between a card and the edge of the glass.
const ROUND_EDGE_MARGIN_REF_PX: u32 = 12;
/// Height of the band at the bottom of a round panel that opens settings.
const ROUND_FOOTER_REF_PX: u32 = 86;
/// Padding around the grid on a rectangular panel.
const RECT_PADDING_REF_PX: u32 = 12;
/// Width of the settings target in a rectangular panel's header.
const RECT_SETTINGS_WIDTH_REF_PX: u32 = 116;
const CARD_CORNER_REF_PX: u32 = 26;
const CARD_PADDING_REF_PX: u32 = 16;
const QUALITY_DOT_RADIUS_REF_PX: u32 = 6;
const MORE_DOT_RADIUS_REF_PX: u32 = 5;
const MIN_DOT_RADIUS_PX: u32 = 2;
const UNIT_GAP_REF_PX: u32 = 6;
const SPARKLINE_STROKE_REF_PX: u32 = 3;
const MIN_SPARKLINE_STROKE_PX: u32 = 2;

// Vertical positions inside a card, as a percentage of its height.
const NAME_CENTER_PERCENT: u32 = 18;
const VALUE_BASELINE_PERCENT: u32 = 59;
const SPARKLINE_TOP_PERCENT: u32 = 68;
const SPARKLINE_BOTTOM_PERCENT: u32 = 91;

/// Opacity of the sparkline's fill directly under the line.
const SPARKLINE_FILL_ALPHA: u8 = 80;
/// Smallest value span the sparkline scales to; anything flatter is drawn
/// as a level line instead of amplified noise.
const SPARKLINE_MIN_RANGE: f32 = 0.001;

/// Maximum number of data points in each sparkline ring buffer.
const SPARKLINE_MAX_POINTS: usize = 30;

const GRID_COLUMNS: usize = 2;
const GRID_SENSOR_COUNT: usize = 4;

/// Sensors shown in the grid, in reading order.
const GRID_SENSORS: [SensorType; GRID_SENSOR_COUNT] = [
    SensorType::Temperature,
    SensorType::Humidity,
    SensorType::Co2,
    SensorType::Lux,
];

/// One card of the grid: a sensor's latest value and recent history.
struct SensorCard {
    sensor: SensorType,
    quality: QualityLevel,
    latest_value: Option<f32>,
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

    /// Record the latest reading; `None` marks the sensor as missing.
    fn update_value(&mut self, value: Option<f32>) {
        let new_quality = value.map_or(self.quality, |v| QualityLevel::assess(self.sensor, v));
        if new_quality != self.quality || self.latest_value != value {
            self.dirty = true;
        }
        self.quality = new_quality;
        self.latest_value = value;

        self.sparkline[self.sparkline_head] = value;
        self.sparkline_head = (self.sparkline_head + 1) % SPARKLINE_MAX_POINTS;
        if self.sparkline_count < SPARKLINE_MAX_POINTS {
            self.sparkline_count += 1;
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

    /// Readings held in the ring buffer, oldest first, skipping gaps.
    fn history(&self) -> heapless::Vec<f32, SPARKLINE_MAX_POINTS> {
        let start = if self.sparkline_count < SPARKLINE_MAX_POINTS {
            0
        } else {
            self.sparkline_head
        };
        (0..self.sparkline_count)
            .filter_map(|offset| self.sparkline[(start + offset) % SPARKLINE_MAX_POINTS])
            .collect()
    }

    fn draw<D: Canvas>(
        &self,
        display: &mut D,
        look: &Look,
        bounds: Rectangle,
        temperature_unit: TemperatureUnit,
    ) {
        fill_rounded_rect(
            display,
            bounds,
            look.px(CARD_CORNER_REF_PX),
            COLOR_FOREGROUND,
        );

        let padding = look.px(CARD_PADDING_REF_PX) as i32;
        let left = bounds.top_left.x + padding;
        let right = bounds.top_left.x + bounds.size.width as i32 - padding;
        let row_at = |percent: u32| bounds.top_left.y + (bounds.size.height * percent / 100) as i32;
        let fonts = look.type_scale;

        let name_y = row_at(NAME_CENTER_PERCENT);
        let dot_radius = look.px(QUALITY_DOT_RADIUS_REF_PX).max(MIN_DOT_RADIUS_PX);
        let name_room = (right - left) as u32 - 3 * dot_radius;
        let name = if fonts.caption.text_width(self.sensor.name()) <= name_room {
            self.sensor.name()
        } else {
            self.sensor.short_name()
        };
        fonts.caption.draw(
            display,
            name,
            Point::new(left, name_y),
            LEFT_MIDDLE,
            LIGHT_GRAY,
        );
        if self.latest_value.is_some() {
            let dot = Point::new(right - dot_radius as i32, name_y);
            fill_circle(display, dot, dot_radius, self.quality.foreground_color());
        }

        let (shown, unit) = if self.sensor == SensorType::Temperature {
            (
                self.latest_value
                    .map(|value| temperature_unit.convert(value)),
                temperature_unit.unit_label(),
            )
        } else {
            (self.latest_value, self.sensor.unit())
        };
        let mut text = heapless::String::<16>::new();
        let _ = write_reading(&mut text, shown, self.sensor.log_precision());

        let baseline = Point::new(left, row_at(VALUE_BASELINE_PERCENT));
        let on_baseline = (HAlign::Left, VAlign::Baseline);
        let value_color = if shown.is_some() { WHITE } else { LIGHT_GRAY };
        let value_width = fonts
            .value
            .draw(display, &text, baseline, on_baseline, value_color);
        if shown.is_some() {
            let unit_x = left + value_width as i32 + look.px(UNIT_GAP_REF_PX) as i32;
            fonts.caption.draw(
                display,
                unit,
                Point::new(unit_x, baseline.y),
                on_baseline,
                LIGHT_GRAY,
            );
        }

        let plot = Rectangle::with_corners(
            Point::new(left, row_at(SPARKLINE_TOP_PERCENT)),
            Point::new(right - 1, row_at(SPARKLINE_BOTTOM_PERCENT)),
        );
        self.draw_sparkline(display, look, plot);
    }

    /// Screen-space curve of `values` scaled to fill `plot`.
    fn curve(values: &[f32], plot: Rectangle) -> heapless::Vec<CurvePoint, SPARKLINE_MAX_POINTS> {
        let low = values.iter().copied().fold(f32::INFINITY, f32::min);
        let high = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let range = high - low;
        let width = (plot.size.width as i32 * SUBPIXELS_PER_PX) as f32;
        let height = (plot.size.height as i32 * SUBPIXELS_PER_PX) as f32;
        let left = plot.top_left.x * SUBPIXELS_PER_PX;
        let bottom = (plot.top_left.y + plot.size.height as i32) * SUBPIXELS_PER_PX;
        let last = (values.len().max(2) - 1) as f32;

        values
            .iter()
            .enumerate()
            .map(|(index, value)| {
                // A flat series sits mid-plot rather than on the floor.
                let level = if range < SPARKLINE_MIN_RANGE {
                    0.5
                } else {
                    (value - low) / range
                };
                CurvePoint {
                    x: left + (width * index as f32 / last) as i32,
                    y: bottom - (height * level) as i32,
                }
            })
            .collect()
    }

    fn draw_sparkline<D: Canvas>(&self, display: &mut D, look: &Look, plot: Rectangle) {
        let stroke = look
            .px(SPARKLINE_STROKE_REF_PX)
            .max(MIN_SPARKLINE_STROKE_PX);
        let values = self.history();
        let bottom = plot.top_left.y + plot.size.height as i32;

        if values.len() < 2 {
            // Nothing to plot yet: a quiet baseline keeps the card's shape.
            let level = [
                CurvePoint::from_px(plot.top_left.x, bottom),
                CurvePoint::from_px(plot.top_left.x + plot.size.width as i32, bottom),
            ];
            stroke_curve(display, &level, stroke, COLOR_STROKE);
            return;
        }

        // Keep the stroke's full width inside the plot at both extremes.
        let inset = stroke.div_ceil(2);
        let inner = Rectangle::new(
            plot.top_left + Point::new(0, inset as i32),
            Size::new(
                plot.size.width,
                plot.size.height.saturating_sub(2 * inset).max(1),
            ),
        );
        let curve = Self::curve(&values, inner);
        let color = self.quality.foreground_color();
        fill_under_curve(
            display,
            &curve,
            plot.top_left.y,
            bottom,
            color,
            SPARKLINE_FILL_ALPHA,
        );
        stroke_curve(display, &curve, stroke, color);
    }
}

/// Where everything on the page sits for one panel.
struct GridLayout {
    cards: [Rectangle; GRID_SENSOR_COUNT],
    /// Area that opens settings when touched.
    settings_zone: Rectangle,
    /// Centre of the settings dots.
    settings_dots: Point,
}

impl GridLayout {
    fn new(look: &Look) -> Self {
        if look.profile.is_round() {
            Self::round(look)
        } else {
            Self::rectangular(look)
        }
    }

    fn round(look: &Look) -> Self {
        let profile = look.profile;
        let gap = look.px(GRID_GAP_REF_PX);
        let card_height = look.px(ROUND_CARD_HEIGHT_REF_PX);
        let margin = look.px(ROUND_EDGE_MARGIN_REF_PX);
        let grid_top = profile.center().y - (card_height + gap / 2) as i32;

        let mut cards = [Rectangle::zero(); GRID_SENSOR_COUNT];
        for (index, card) in cards.iter_mut().enumerate() {
            let (row, column) = (index / GRID_COLUMNS, index % GRID_COLUMNS);
            let top = grid_top + (row as u32 * (card_height + gap)) as i32;
            let band = profile.safe_band(top, card_height, margin);
            let width = band.size.width.saturating_sub(gap) / GRID_COLUMNS as u32;
            let x = band.top_left.x + (column as u32 * (width + gap)) as i32;
            *card = Rectangle::new(Point::new(x, top), Size::new(width, card_height));
        }

        let footer = look.px(ROUND_FOOTER_REF_PX);
        let footer_top = profile.height_px() as i32 - footer as i32;
        Self {
            cards,
            settings_zone: Rectangle::new(
                Point::new(0, footer_top),
                Size::new(profile.width_px() as u32, footer),
            ),
            settings_dots: Point::new(profile.center().x, footer_top + footer as i32 / 2),
        }
    }

    fn rectangular(look: &Look) -> Self {
        let profile = look.profile;
        let gap = look.px(GRID_GAP_REF_PX);
        let padding = look.px(RECT_PADDING_REF_PX);
        let header = look.header_zone();
        let top = header.size.height as i32;
        let width =
            (profile.width_px() as u32).saturating_sub(2 * padding + gap) / GRID_COLUMNS as u32;
        let rows = (GRID_SENSOR_COUNT / GRID_COLUMNS) as u32;
        let height = (profile.height_px() as u32)
            .saturating_sub(header.size.height + padding + gap * (rows - 1))
            / rows;

        let mut cards = [Rectangle::zero(); GRID_SENSOR_COUNT];
        for (index, card) in cards.iter_mut().enumerate() {
            let (row, column) = (index / GRID_COLUMNS, index % GRID_COLUMNS);
            let x = padding as i32 + (column as u32 * (width + gap)) as i32;
            let y = top + (row as u32 * (height + gap)) as i32;
            *card = Rectangle::new(Point::new(x, y), Size::new(width, height));
        }

        let zone_width = look.px(RECT_SETTINGS_WIDTH_REF_PX);
        let zone_left = profile.width_px() as i32 - zone_width as i32;
        Self {
            cards,
            settings_zone: Rectangle::new(
                Point::new(zone_left, 0),
                Size::new(zone_width, header.size.height),
            ),
            settings_dots: Point::new(zone_left + zone_width as i32 / 2, look.header_center().y),
        }
    }
}

/// Home page showing a 2×2 grid of sensor cards.
pub struct HomeGridPage {
    bounds: Rectangle,
    look: Look,
    layout: GridLayout,
    cards: [SensorCard; GRID_SENSOR_COUNT],
    temperature_unit: TemperatureUnit,
    dirty: bool,
}

impl HomeGridPage {
    pub fn new(profile: DisplayProfile) -> Self {
        let look = Look::new(profile);
        Self {
            bounds: profile.bounds(),
            look,
            layout: GridLayout::new(&look),
            cards: GRID_SENSORS.map(SensorCard::new),
            temperature_unit: TemperatureUnit::default(),
            dirty: true,
        }
    }

    /// Populate cards and sparklines from the background data store.
    pub fn load_from_store(&mut self, store: &SensorDataStore) {
        if let Some(data) = store.latest() {
            self.update_cards(data);
        }

        for card in &mut self.cards {
            let (buffer, count, head) = store.sparkline(card.sensor.index());
            card.sparkline = *buffer;
            card.sparkline_count = count;
            card.sparkline_head = head;
        }

        self.dirty = true;
    }

    fn update_cards(&mut self, data: &SensorData) {
        for card in &mut self.cards {
            card.update_value(card.sensor.value_from(data));
        }
    }
}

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
        let TouchEvent::Press(point) = event else {
            return None;
        };
        let point = point.to_point();
        if self.layout.settings_zone.contains(point) {
            return Some(Action::NavigateToPage(PageId::Settings));
        }
        self.cards
            .iter()
            .zip(&self.layout.cards)
            .find(|(_, bounds)| bounds.contains(point))
            .map(|(card, _)| Action::NavigateToPage(card.trend_page_id()))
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

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        draw_header(display, &self.look, PAGE_TITLE, false);
        let dot_radius = self.look.px(MORE_DOT_RADIUS_REF_PX).max(MIN_DOT_RADIUS_PX);
        draw_more_dots(display, self.layout.settings_dots, dot_radius, LIGHT_GRAY);

        for (card, bounds) in self.cards.iter().zip(&self.layout.cards) {
            card.draw(display, &self.look, *bounds, self.temperature_unit);
        }
        Ok(())
    }

    fn bounds(&self) -> Rectangle {
        self.bounds
    }

    fn is_dirty(&self) -> bool {
        self.dirty || self.cards.iter().any(|card| card.dirty)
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
    use crate::ui::core::TouchPoint;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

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

    fn press(point: Point) -> TouchEvent {
        TouchEvent::Press(TouchPoint {
            x: point.x as u16,
            y: point.y as u16,
        })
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

    #[test]
    fn cards_stay_on_the_glass_and_do_not_overlap() {
        for profile in PROFILES {
            let layout = GridLayout::new(&Look::new(profile));
            for (index, card) in layout.cards.iter().enumerate() {
                let bottom_right = card.bottom_right().expect("card is not empty");
                for corner in [
                    card.top_left,
                    Point::new(bottom_right.x, card.top_left.y),
                    Point::new(card.top_left.x, bottom_right.y),
                    bottom_right,
                ] {
                    assert!(profile.is_visible(corner), "{profile:?} card {index}");
                }
                for other in &layout.cards[index + 1..] {
                    assert!(card.intersection(other).is_zero_sized());
                }
                assert!(card.intersection(&layout.settings_zone).is_zero_sized());
            }
        }
    }

    #[test]
    fn cards_on_the_amoled_are_finger_sized() {
        /// 9 mm on the 466 px, 36.35 mm panel.
        const MIN_TOUCH_PX: u32 = 116;
        let layout = GridLayout::new(&Look::new(DisplayProfile::ROUND_466));
        for card in layout.cards {
            assert!(card.size.width >= MIN_TOUCH_PX && card.size.height >= MIN_TOUCH_PX);
        }
    }

    #[test]
    fn touching_a_card_opens_its_trend_and_the_dots_open_settings() {
        for profile in PROFILES {
            let mut page = HomeGridPage::new(profile);
            let expected = [
                PageId::TrendTemperature,
                PageId::TrendHumidity,
                PageId::TrendCo2,
                PageId::TrendLux,
            ];
            for (index, page_id) in expected.into_iter().enumerate() {
                let center = page.layout.cards[index].center();
                assert_eq!(
                    page.handle_touch(press(center)),
                    Some(Action::NavigateToPage(page_id))
                );
            }
            let dots = page.layout.settings_dots;
            assert_eq!(
                page.handle_touch(press(dots)),
                Some(Action::NavigateToPage(PageId::Settings))
            );
        }
    }

    #[test]
    fn history_is_oldest_first_and_skips_gaps() {
        let mut card = SensorCard::new(SensorType::Co2);
        for value in [Some(1.0), None, Some(3.0)] {
            card.update_value(value);
        }
        assert_eq!(card.history().as_slice(), &[1.0, 3.0]);

        for step in 0..SPARKLINE_MAX_POINTS {
            card.update_value(Some(step as f32));
        }
        let history = card.history();
        assert_eq!(history.len(), SPARKLINE_MAX_POINTS);
        assert_eq!(history.first(), Some(&0.0));
        assert_eq!(history.last(), Some(&((SPARKLINE_MAX_POINTS - 1) as f32)));
    }

    #[test]
    fn sparkline_curve_spans_the_plot() {
        let plot = Rectangle::new(Point::new(10, 20), Size::new(100, 40));
        let curve = SensorCard::curve(&[1.0, 3.0, 2.0], plot);
        assert_eq!(curve[0], CurvePoint::from_px(10, 60));
        assert_eq!(curve[1], CurvePoint::from_px(60, 20));
        assert_eq!(curve[2].x, 110 * SUBPIXELS_PER_PX);

        let flat = SensorCard::curve(&[5.0, 5.0], plot);
        assert!(flat.iter().all(|point| point.y == 40 * SUBPIXELS_PER_PX));
    }
}
