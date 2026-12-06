//! Trend page: one sensor's recent history as a smooth graph.

use core::fmt::Write;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use heapless::String;

use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::Page;
use crate::sensors::SensorType;
use crate::storage::accumulator::RollupEvent;
use crate::storage::{RawSample, Rollup, RollupTier, TimeWindow};
use crate::ui::core::{Action, PageEvent, PageId, TouchEvent};
use crate::ui::gfx::{
    CENTERED, Canvas, Font, HAlign, LEFT_MIDDLE, RIGHT_MIDDLE, SUBPIXELS_PER_PX, VAlign,
    fill_circle, fill_under_curve, stroke_curve,
};
use crate::ui::kit::{Look, draw_back_chevron, draw_forward_chevron, draw_header};
use crate::ui::reading::write_reading;
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND, COLOR_STROKE, LIGHT_GRAY, WHITE};

use super::constants::{
    FILL_TOP_ALPHA, GUIDE_LINE_COUNT, LAYOUT, MIN_STROKE_PX, NOW_DOT_HALO_PX, NOW_LABEL,
    PLOT_SIDE_MARGIN_REF_PX, STROKE_REF_PX, VALUE_CAP_HEIGHT_REF_PX, VALUE_UNIT_GAP_REF_PX,
    WINDOW_GROWTH_CHUNK_SECS,
};
use super::data::TrendDataBuffer;
use super::plot::build_runs;
use super::stats::{STAT_COUNT, TrendStats};

/// Shown in the plot while there is nothing to draw.
const NO_DATA_LABEL: &str = "No data yet";
const COLLECTING_LABEL: &str = "Collecting data";
/// Fewest readings that make a line.
const MIN_PLOT_VALUES: usize = 2;

type Label = String<16>;

/// Graph, current value and statistics for one sensor over one time window.
pub struct TrendPage {
    profile: DisplayProfile,
    look: Look,
    sensor: SensorType,
    window: TimeWindow,
    data_buffer: TrendDataBuffer,
    dirty: bool,
    stats: TrendStats,
    current_quality: QualityLevel,
    current_timestamp: u32,
}

impl TrendPage {
    /// An empty trend page; the caller loads its history.
    pub fn new(profile: DisplayProfile, sensor: SensorType, window: TimeWindow) -> Self {
        Self {
            profile,
            look: Look::new(profile),
            sensor,
            window,
            data_buffer: TrendDataBuffer::new(sensor),
            dirty: true,
            stats: TrendStats::default(),
            current_quality: QualityLevel::Good,
            current_timestamp: 0,
        }
    }

    pub fn sensor(&self) -> SensorType {
        self.sensor
    }

    /// The time window the page plots.
    pub fn window(&self) -> TimeWindow {
        self.window
    }

    pub fn load_historical_data(&mut self, rollups: &[Rollup], current_time: u32) {
        self.data_buffer.load_rollups(rollups);
        self.current_timestamp = current_time;
        self.update_stats();
        self.mark_dirty();
    }

    pub fn load_historical_raw_samples(&mut self, samples: &[RawSample], current_time: u32) {
        self.data_buffer.load_raw_samples(samples);
        self.current_timestamp = current_time;
        self.update_stats();
        self.mark_dirty();
    }

    fn update_stats(&mut self) {
        let effective_window_secs = self.effective_window_secs();
        self.stats = self
            .data_buffer
            .calculate_stats(effective_window_secs, self.current_timestamp);

        if self.stats.count > 0 {
            self.current_quality = QualityLevel::assess(
                self.sensor,
                self.sensor.display_value_from_stored(self.stats.avg),
            );
        }
    }

    /// The window actually plotted: it grows in chunks with the data
    /// collected so far, up to the page's nominal window.
    fn effective_window_secs(&self) -> u32 {
        let window_secs = self.window.duration_secs();
        let chunk_secs = WINDOW_GROWTH_CHUNK_SECS.min(window_secs).max(1);

        let Some(oldest_ts) = self.data_buffer.oldest_timestamp() else {
            return window_secs;
        };

        let span_secs = self.current_timestamp.saturating_sub(oldest_ts);
        if span_secs == 0 {
            return chunk_secs.min(window_secs);
        }

        let rounded_span = span_secs.div_ceil(chunk_secs) * chunk_secs;
        rounded_span.clamp(chunk_secs, window_secs)
    }

    /// Row `reference_px` below the top of the reference panel.
    fn row(&self, reference_px: u32) -> i32 {
        self.look.px(reference_px) as i32
    }

    /// The area the curve is drawn in: as wide as the glass allows at its
    /// height, less a margin.
    fn plot_area(&self) -> Rectangle {
        let top = self.row(LAYOUT.plot_top_ref_px);
        let height = (self.row(LAYOUT.plot_bottom_ref_px) - top).max(1) as u32;
        let margin = self.look.px(PLOT_SIDE_MARGIN_REF_PX);
        self.profile.safe_band(top, height, margin)
    }

    fn accent(&self) -> Rgb565 {
        if self.stats.count > 0 {
            self.current_quality.foreground_color()
        } else {
            LIGHT_GRAY
        }
    }

    fn center_x(&self) -> i32 {
        self.profile.center().x
    }

    /// "< 30m >  Excellent": the window between the chevrons that switch
    /// it, then the verdict in its colour. A chevron is dim when there is no
    /// window further that way.
    fn draw_subtitle<D: Canvas>(&self, display: &mut D) {
        let font = self.look.type_scale.caption;
        let y = self.row(LAYOUT.subtitle_ref_px);
        let cap = font.cap_height_px;
        let window = self.window.label();
        let window_width = font.text_width(window) as i32;
        // Each chevron sits in a square one cap height wide.
        let switch_width = window_width + 2 * (cap + cap / 2);
        let quality = (self.stats.count > 0).then_some(self.current_quality);
        let quality_width =
            quality.map_or(0, |quality| cap + font.text_width(quality.label()) as i32);
        let left = self.center_x() - (switch_width + quality_width) / 2;

        let chevron_color = |available: bool| if available { LIGHT_GRAY } else { COLOR_STROKE };
        draw_back_chevron(
            display,
            &self.look,
            Point::new(left + cap / 2, y),
            cap as u32,
            chevron_color(self.window.shorter().is_some()),
        );
        font.draw(
            display,
            window,
            Point::new(left + switch_width / 2, y),
            CENTERED,
            WHITE,
        );
        draw_forward_chevron(
            display,
            &self.look,
            Point::new(left + switch_width - cap / 2, y),
            cap as u32,
            chevron_color(self.window.longer().is_some()),
        );

        if let Some(quality) = quality {
            font.draw(
                display,
                quality.label(),
                Point::new(left + switch_width + cap, y),
                LEFT_MIDDLE,
                quality.foreground_color(),
            );
        }
    }

    /// The window a press at `point` switches to: shorter on the left half
    /// of the page, longer on the right.
    fn window_at(&self, point: Point) -> Option<TimeWindow> {
        if point.x < self.center_x() {
            self.window.shorter()
        } else {
            self.window.longer()
        }
    }

    /// The largest numeral font no taller than the value row allows.
    fn value_font(&self) -> &'static Font {
        let limit = self.look.px(VALUE_CAP_HEIGHT_REF_PX) as i32;
        let fonts = self.look.type_scale.hero;
        fonts
            .iter()
            .copied()
            .find(|font| font.cap_height_px <= limit)
            .unwrap_or(self.look.type_scale.value)
    }

    /// The latest reading with its unit, centred as one group on a baseline.
    fn draw_value<D: Canvas>(&self, display: &mut D) {
        let latest = self
            .data_buffer
            .latest_value()
            .map(|stored| self.sensor.display_value_from_stored(stored));
        let mut text = Label::new();
        let _ = write_reading(&mut text, latest, self.sensor.log_precision());

        let value_font = self.value_font();
        let unit_font = self.look.type_scale.body;
        let unit = self.sensor.unit();
        let gap = self.look.px(VALUE_UNIT_GAP_REF_PX) as i32;
        let value_width = value_font.text_width(&text) as i32;
        let total = value_width + gap + unit_font.text_width(unit) as i32;
        let left = self.center_x() - total / 2;
        let baseline = self.row(LAYOUT.value_ref_px) + value_font.cap_height_px / 2;
        let color = if latest.is_some() { WHITE } else { LIGHT_GRAY };

        let align = (HAlign::Left, VAlign::Baseline);
        value_font.draw(display, &text, Point::new(left, baseline), align, color);
        let unit_at = Point::new(left + value_width + gap, baseline);
        unit_font.draw(display, unit, unit_at, align, LIGHT_GRAY);
    }

    fn draw_guides<D: Canvas>(&self, display: &mut D, plot: Rectangle) -> Result<(), D::Error> {
        let last = GUIDE_LINE_COUNT.saturating_sub(1).max(1);
        for index in 0..GUIDE_LINE_COUNT {
            let y = plot.top_left.y + (plot.size.height * index / last) as i32;
            let line = Rectangle::new(
                Point::new(plot.top_left.x, y),
                Size::new(plot.size.width, 1),
            );
            display.fill_solid(&line, COLOR_FOREGROUND)?;
        }
        Ok(())
    }

    fn draw_plot<D: Canvas>(&self, display: &mut D) -> Result<(), D::Error> {
        let plot = self.plot_area();
        self.draw_guides(display, plot)?;

        let window_secs = self.effective_window_secs();
        let data = self
            .data_buffer
            .get_window_data(window_secs, self.current_timestamp);
        let value_count = data.iter().filter(|(_, value)| value.is_some()).count();
        if value_count < MIN_PLOT_VALUES {
            let message = if value_count == 0 {
                NO_DATA_LABEL
            } else {
                COLLECTING_LABEL
            };
            self.look
                .type_scale
                .body
                .draw(display, message, plot.center(), CENTERED, LIGHT_GRAY);
            return Ok(());
        }

        let window_start = self.current_timestamp.saturating_sub(window_secs);
        let runs = build_runs(&data, window_start, window_secs, plot);
        let color = self.accent();
        let stroke = self.look.px(STROKE_REF_PX).max(MIN_STROKE_PX);
        let bottom = plot.top_left.y + plot.size.height as i32;
        for run in &runs {
            fill_under_curve(display, run, plot.top_left.y, bottom, color, FILL_TOP_ALPHA);
        }
        for run in &runs {
            stroke_curve(display, run, stroke, color);
        }

        // Mark the newest reading, but only if the series reaches the present.
        if let (Some(last_run), Some((_, Some(_)))) = (runs.last(), data.last())
            && let Some(newest) = last_run.last()
        {
            let center = Point::new(newest.x / SUBPIXELS_PER_PX, newest.y / SUBPIXELS_PER_PX);
            fill_circle(display, center, stroke + NOW_DOT_HALO_PX, COLOR_BACKGROUND);
            fill_circle(display, center, stroke, color);
        }
        Ok(())
    }

    /// "-30m" under the left edge of the plot, "now" under the right.
    fn draw_time_labels<D: Canvas>(&self, display: &mut D) {
        let plot = self.plot_area();
        let font = self.look.type_scale.caption;
        let y = self.row(LAYOUT.time_labels_ref_px);
        let mut start = Label::new();
        let _ = write!(start, "-{}", self.window.label());
        font.draw(
            display,
            &start,
            Point::new(plot.top_left.x, y),
            LEFT_MIDDLE,
            LIGHT_GRAY,
        );
        let right = plot.top_left.x + plot.size.width as i32;
        font.draw(
            display,
            NOW_LABEL,
            Point::new(right, y),
            RIGHT_MIDDLE,
            LIGHT_GRAY,
        );
    }

    /// Average, minimum and maximum in three columns.
    fn draw_stats<D: Canvas>(&self, display: &mut D) {
        let label_font = self.look.type_scale.caption;
        let value_font = self.look.type_scale.strong;
        let label_y = self.row(LAYOUT.stat_labels_ref_px);
        let value_y = self.row(LAYOUT.stat_values_ref_px);
        let pitch = self.look.px(LAYOUT.stat_column_pitch_ref_px) as i32;
        let middle = (STAT_COUNT as i32 - 1) / 2;

        let stats = self.stats.labelled_values(self.sensor);
        for (index, (label, value)) in stats.into_iter().enumerate() {
            let x = self.center_x() + (index as i32 - middle) * pitch;
            label_font.draw(display, label, Point::new(x, label_y), CENTERED, LIGHT_GRAY);
            let mut text = Label::new();
            let _ = write_reading(&mut text, value, self.sensor.log_precision());
            let color = if value.is_some() { WHITE } else { LIGHT_GRAY };
            value_font.draw(display, &text, Point::new(x, value_y), CENTERED, color);
        }
    }
}

impl Page for TrendPage {
    fn id(&self) -> PageId {
        PageId::Trend(self.sensor)
    }

    fn title(&self) -> &str {
        self.sensor.name()
    }

    fn on_activate(&mut self) {
        self.mark_dirty();
    }

    fn on_event(&mut self, event: &PageEvent) -> bool {
        match event {
            PageEvent::RollupEvent(rollup_event) => {
                let tier = self.window.preferred_rollup_tier();

                // Only events of the tier this window plots are relevant.
                let should_process = matches!(
                    (tier, rollup_event.as_ref()),
                    (RollupTier::RawSample, RollupEvent::RawSample(_))
                        | (RollupTier::FiveMinute, RollupEvent::Rollup5m(_))
                        | (RollupTier::Hourly, RollupEvent::Rollup1h(_))
                        | (RollupTier::Daily, RollupEvent::RollupDaily(_))
                );
                if !should_process {
                    return false;
                }

                let new_timestamp = match rollup_event.as_ref() {
                    RollupEvent::RawSample(sample) => {
                        self.data_buffer.push_from_raw_sample(sample);
                        sample.timestamp
                    }
                    RollupEvent::Rollup5m(rollup) => {
                        self.data_buffer.push_from_rollup(rollup);
                        rollup.start_ts + TimeWindow::FiveMinutes.duration_secs()
                    }
                    RollupEvent::Rollup1h(rollup) => {
                        self.data_buffer.push_from_rollup(rollup);
                        rollup.start_ts + TimeWindow::OneHour.duration_secs()
                    }
                    RollupEvent::RollupDaily(rollup) => {
                        self.data_buffer.push_from_rollup(rollup);
                        rollup.start_ts + TimeWindow::OneDay.duration_secs()
                    }
                };

                if new_timestamp > self.current_timestamp {
                    self.current_timestamp = new_timestamp;
                }

                self.update_stats();
                self.mark_dirty();
                true
            }
            _ => false,
        }
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        let TouchEvent::Press(point) = event else {
            return None;
        };
        let point = point.to_point();
        if self.look.header_zone().contains(point) {
            return Some(Action::GoBack);
        }
        self.window_at(point).map(Action::SetTrendWindow)
    }

    fn update(&mut self) {}

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        draw_header(display, &self.look, self.sensor.name(), true);
        self.draw_subtitle(display);
        self.draw_value(display);
        self.draw_plot(display)?;
        self.draw_time_labels(display);
        self.draw_stats(display);
        Ok(())
    }

    fn bounds(&self) -> Rectangle {
        self.profile.bounds()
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

    fn page(profile: DisplayProfile) -> TrendPage {
        TrendPage::new(profile, SensorType::Co2, TimeWindow::ThirtyMinutes)
    }

    #[test]
    fn plot_sits_inside_the_glass_on_every_profile() {
        for profile in PROFILES {
            let plot = page(profile).plot_area();
            let bottom_right = plot.bottom_right().expect("plot is not empty");
            for corner in [
                plot.top_left,
                Point::new(bottom_right.x, plot.top_left.y),
                Point::new(plot.top_left.x, bottom_right.y),
                bottom_right,
            ] {
                assert!(profile.is_visible(corner), "{corner:?} is clipped");
            }
            assert!(plot.size.width > profile.width_px() as u32 / 2);
        }
    }

    #[test]
    fn rows_run_top_to_bottom_without_leaving_the_panel() {
        for profile in PROFILES {
            let page = page(profile);
            let rows = [
                LAYOUT.subtitle_ref_px,
                LAYOUT.value_ref_px,
                LAYOUT.plot_top_ref_px,
                LAYOUT.plot_bottom_ref_px,
                LAYOUT.time_labels_ref_px,
                LAYOUT.stat_labels_ref_px,
                LAYOUT.stat_values_ref_px,
            ]
            .map(|reference| page.row(reference));
            assert!(rows.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(rows[rows.len() - 1] < profile.height_px() as i32);
        }
    }

    fn press(x: u16, y: u16) -> TouchEvent {
        TouchEvent::Press(TouchPoint { x, y })
    }

    #[test]
    fn the_header_goes_back() {
        let mut page = page(DisplayProfile::ROUND_466);
        assert_eq!(page.handle_touch(press(233, 40)), Some(Action::GoBack));
    }

    #[test]
    fn the_sides_of_the_page_step_through_the_windows() {
        let profile = DisplayProfile::ROUND_466;
        let mut page = TrendPage::new(profile, SensorType::Co2, TimeWindow::ThirtyMinutes);
        assert_eq!(
            page.handle_touch(press(100, 250)),
            Some(Action::SetTrendWindow(TimeWindow::FiveMinutes))
        );
        assert_eq!(
            page.handle_touch(press(360, 250)),
            Some(Action::SetTrendWindow(TimeWindow::OneHour))
        );
    }

    #[test]
    fn the_windows_stop_at_both_ends() {
        let profile = DisplayProfile::ROUND_466;
        let mut shortest = TrendPage::new(profile, SensorType::Co2, TimeWindow::OneMinute);
        assert_eq!(shortest.handle_touch(press(100, 250)), None);
        let mut longest = TrendPage::new(profile, SensorType::Co2, TimeWindow::OneWeek);
        assert_eq!(longest.handle_touch(press(360, 250)), None);
    }

    #[test]
    fn an_empty_page_draws_without_data() {
        for profile in PROFILES {
            let mut page = page(profile);
            let mut canvas = FrameBuffer::new(&profile);
            assert!(page.draw_page(&mut canvas).is_ok());
            assert_eq!(page.accent(), LIGHT_GRAY);
        }
    }
}
