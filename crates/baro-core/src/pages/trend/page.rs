//! TrendPage implementation and Page trait

use alloc::vec::Vec;
use embedded_graphics::Drawable as EgDrawable;
use embedded_graphics::mono_font::iso_8859_1::FONT_10X20;
use embedded_graphics::mono_font::{MonoTextStyle, iso_8859_1::FONT_6X10};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use heapless::Vec as HeaplessVec;

use crate::display_profile::DisplayProfile;
use crate::metrics::QualityLevel;
use crate::pages::Page;
use crate::sensors::SensorType;
use crate::storage::accumulator::RollupEvent;
use crate::storage::{RawSample, Rollup, RollupTier, TimeWindow};
use crate::ui::components::graph::{
    CurrentValueDisplay, CurrentValuePosition, DataPoint, DataSeries, GradientFill, Graph,
    GridConfig, HorizontalGridLines, LabelFormatter, LineStyle, SeriesStyle, XAxisConfig,
};
use crate::ui::core::{Action, DirtyRegion, PageEvent, PageId, TouchEvent};
use crate::ui::round::RoundFrame;
use crate::ui::{Container, Direction, Drawable, Padding, Style, WHITE};

use core::fmt::Write;

extern crate alloc;
use alloc::{boxed::Box, string::String};

use crate::ui::FONT_6X10_CHAR_HEIGHT_PX;
use crate::ui::styling::proportional_height;

use super::constants::{
    BACK_ARROW_OFFSET_X_PX, BACK_TOUCH_WIDTH_PX, COLOR_FOREGROUND, CURRENT_VALUE_OFFSET_X_PX,
    CURRENT_VALUE_OFFSET_Y_PX, FAINT_GRAY, GRADIENT_FILL_HEIGHT_PX, GRADIENT_FILL_OPACITY,
    HEADER_HEIGHT_PERCENT, HEADER_HEIGHT_PX, HEADER_TITLE_PADDING_LEFT_PX,
    HEADER_TITLE_PILL_GAP_PX, LIGHT_GRAY, MAX_DATA_POINTS, QUALITY_INDICATOR_BORDER_WIDTH_PX,
    QUALITY_INDICATOR_CORNER_RADIUS_PX, QUALITY_INDICATOR_HEIGHT_PX,
    QUALITY_INDICATOR_MARGIN_RIGHT_PX, QUALITY_INDICATOR_PADDING_HORIZONTAL_PX,
    QUALITY_INDICATOR_PADDING_VERTICAL_PX, QUALITY_INDICATOR_TEXT_PADDING_PX, SERIES_LINE_WIDTH_PX,
    STATS_HEIGHT_PERCENT, STATS_HEIGHT_PX, STATS_STACKED_LINE_PITCH_PX, WINDOW_GROWTH_CHUNK_SECS,
};
use super::data::TrendDataBuffer;
use super::layout::{StatText, choose_header_text, stat_text, text_width_px};
use super::round::{GRAPH_BOTTOM_PERCENT, GRAPH_TOP_PERCENT, STATS_TOP_PERCENT};
use super::stats::{STAT_COUNT, TrendStats};

/// Trend page displaying time-series graph and statistics
pub struct TrendPage {
    bounds: Rectangle,
    /// Set on round panels, which use the layout in [`super::round`].
    round: Option<RoundFrame>,
    pub(super) sensor: SensorType,
    pub(super) window: TimeWindow,
    pub(super) data_buffer: TrendDataBuffer,
    dirty: bool,

    // Layout sections
    header_bounds: Rectangle,
    graph_bounds: Rectangle,
    pub(super) stats_bounds: Rectangle,

    // Custom graph component
    graph: Graph<1, MAX_DATA_POINTS>,

    // Cached state
    pub(super) stats: TrendStats,
    pub(super) current_quality: QualityLevel,
    current_timestamp: u32,

    // Flag to track if initial data has been requested
    initial_data_loaded: bool,
}

impl TrendPage {
    /// Create a trend page for `sensor` over `window`, laid out for the panel
    /// described by `profile`.
    pub fn new(profile: DisplayProfile, sensor: SensorType, window: TimeWindow) -> Self {
        let bounds = profile.bounds();
        let round = RoundFrame::new(profile);
        let (header_bounds, graph_bounds, stats_bounds) = match round {
            Some(frame) => Self::round_sections(&frame),
            None => Self::rect_sections(bounds),
        };

        let axis_font = round.map_or(&FONT_6X10, |frame| frame.detail_font());

        // Create graph with default configuration matching image design
        let mut graph = Graph::new(graph_bounds)
            .with_background(QualityLevel::Good.background_color())
            .with_grid(GridConfig {
                vertical_lines: None,
                horizontal_lines: Some(HorizontalGridLines {
                    count: 3,
                    color: FAINT_GRAY,
                    width: 1,
                    style: LineStyle::Solid,
                }),
            })
            .with_x_axis(XAxisConfig {
                label_count: 3,
                label_formatter: LabelFormatter::TimeOffset { now_label: "NOW" },
                label_style: MonoTextStyle::new(axis_font, LIGHT_GRAY),
                show_axis_line: false,
            });

        let _ = graph.add_series(DataSeries::new());

        Self {
            bounds,
            round,
            sensor,
            window,
            data_buffer: TrendDataBuffer::new(sensor),
            dirty: true,
            header_bounds,
            graph_bounds,
            stats_bounds,
            graph,
            stats: TrendStats::default(),
            current_quality: QualityLevel::Good,
            current_timestamp: 0,
            initial_data_loaded: false,
        }
    }

    /// Header, graph and stats sections stacked in a rectangular page.
    fn rect_sections(bounds: Rectangle) -> (Rectangle, Rectangle, Rectangle) {
        let header_height =
            proportional_height(bounds.size.height, HEADER_HEIGHT_PERCENT, HEADER_HEIGHT_PX);
        let stats_height =
            proportional_height(bounds.size.height, STATS_HEIGHT_PERCENT, STATS_HEIGHT_PX);
        let graph_height = bounds
            .size
            .height
            .saturating_sub(header_height + stats_height);

        let header_bounds =
            Rectangle::new(bounds.top_left, Size::new(bounds.size.width, header_height));

        let graph_bounds = Rectangle::new(
            Point::new(bounds.top_left.x, bounds.top_left.y + header_height as i32),
            Size::new(bounds.size.width, graph_height),
        );

        let stats_bounds = Rectangle::new(
            Point::new(
                bounds.top_left.x,
                bounds.top_left.y + (header_height + graph_height) as i32,
            ),
            Size::new(bounds.size.width, stats_height),
        );

        (header_bounds, graph_bounds, stats_bounds)
    }

    /// Sections of the round layout: the top cap (back), the graph in the
    /// bezel-safe band across the middle, and the stats below it.
    fn round_sections(frame: &RoundFrame) -> (Rectangle, Rectangle, Rectangle) {
        let graph_top = frame.y_at(GRAPH_TOP_PERCENT);
        let graph_bottom = frame.y_at(GRAPH_BOTTOM_PERCENT);
        let stats_top = frame.y_at(STATS_TOP_PERCENT);
        (
            frame.header_zone(),
            frame.band(graph_top, (graph_bottom - graph_top) as u32),
            frame.band(stats_top, (frame.content_bottom() - stats_top) as u32),
        )
    }

    /// Load historical data into the trend page buffer
    /// This should be called once when the page is created or activated
    pub fn load_historical_data(&mut self, rollups: &[Rollup], current_time: u32) {
        self.data_buffer.load_rollups(rollups);
        self.current_timestamp = current_time;
        self.update_stats();
        self.initial_data_loaded = true;
        self.mark_dirty();
    }

    /// Load historical raw samples into the trend page buffer
    /// This should be called for short time windows (1m, 5m)
    pub fn load_historical_raw_samples(&mut self, samples: &[RawSample], current_time: u32) {
        self.data_buffer.load_raw_samples(samples);
        self.current_timestamp = current_time;
        self.update_stats();
        self.initial_data_loaded = true;
        self.mark_dirty();
    }

    /// Update cached statistics and quality level
    fn update_stats(&mut self) {
        let effective_window_secs = self.effective_window_secs();
        self.stats = self
            .data_buffer
            .calculate_stats(effective_window_secs, self.current_timestamp);

        // Assess quality based on average value
        if self.stats.count > 0 {
            self.current_quality = QualityLevel::assess(
                self.sensor,
                self.sensor.display_value_from_stored(self.stats.avg),
            );
        }
    }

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

    /// Back button touch bounds: top-left of the header, or the whole top
    /// cap on round panels.
    fn back_touch_bounds(&self) -> Rectangle {
        if self.round.is_some() {
            return self.header_bounds;
        }
        Rectangle::new(
            self.header_bounds.top_left,
            Size::new(BACK_TOUCH_WIDTH_PX, self.header_bounds.size.height),
        )
    }

    /// Bounds of the quality pill holding `label`, right-aligned in the header.
    fn quality_pill_bounds(&self, label: &str) -> Rectangle {
        let header = self.header_bounds;
        let width = text_width_px(label) + QUALITY_INDICATOR_TEXT_PADDING_PX;
        let y = header.top_left.y
            + (header.size.height as i32 - QUALITY_INDICATOR_HEIGHT_PX as i32) / 2;
        let x = header.top_left.x + header.size.width as i32
            - width as i32
            - QUALITY_INDICATOR_MARGIN_RIGHT_PX;
        Rectangle::new(
            Point::new(x, y),
            Size::new(width, QUALITY_INDICATOR_HEIGHT_PX),
        )
    }

    /// Horizontal room for the title when the pill holds `label`.
    fn title_room_px(&self, label: &str) -> u32 {
        let title_x = self.header_bounds.top_left.x + HEADER_TITLE_PADDING_LEFT_PX;
        let pill_x = self.quality_pill_bounds(label).top_left.x;
        (pill_x - title_x - HEADER_TITLE_PILL_GAP_PX).max(0) as u32
    }

    /// Draw the header with back button, title and quality indicator
    fn draw_header<D>(&self, display: &mut D) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb565>,
    {
        // Clear header area with foreground color
        self.header_bounds
            .into_styled(PrimitiveStyle::with_fill(COLOR_FOREGROUND))
            .draw(display)?;

        let text_style = MonoTextStyle::new(&FONT_6X10, WHITE);
        let header_text =
            choose_header_text(self.sensor, self.window, self.current_quality, |label| {
                self.title_room_px(label)
            });

        // Center text vertically in header
        let title_y = self.header_bounds.top_left.y
            + (self.header_bounds.size.height as i32 - FONT_6X10_CHAR_HEIGHT_PX as i32) / 2;

        // Back arrow
        Text::with_alignment(
            "<",
            Point::new(
                self.header_bounds.top_left.x + BACK_ARROW_OFFSET_X_PX,
                title_y,
            ),
            text_style,
            Alignment::Left,
        )
        .draw(display)?;

        Text::with_alignment(
            &header_text.title,
            Point::new(
                self.header_bounds.top_left.x + HEADER_TITLE_PADDING_LEFT_PX,
                title_y,
            ),
            text_style,
            Alignment::Left,
        )
        .draw(display)?;

        // A window without a reading has no quality to show.
        if self.stats.count == 0 {
            return Ok(());
        }

        // Draw quality indicator on the right - round pill-shaped with two-tone color
        let quality_text = header_text.quality;
        let quality_bounds = self.quality_pill_bounds(quality_text);
        let indicator_width = quality_bounds.size.width;

        // Use two-tone color scheme: darker background, brighter foreground border
        let quality_style = Style::new()
            .with_background(self.current_quality.background_color())
            .with_foreground(WHITE)
            .with_border(
                self.current_quality.foreground_color(),
                QUALITY_INDICATOR_BORDER_WIDTH_PX,
            );

        let mut container = Container::<1>::new(quality_bounds, Direction::Horizontal)
            .with_style(quality_style)
            .with_corner_radius(QUALITY_INDICATOR_CORNER_RADIUS_PX)
            .with_padding(Padding::symmetric(
                QUALITY_INDICATOR_PADDING_VERTICAL_PX,
                QUALITY_INDICATOR_PADDING_HORIZONTAL_PX,
            ))
            .with_alignment(crate::ui::Alignment::Center);

        let text_bounds = Rectangle::new(
            Point::zero(),
            Size::new(indicator_width, QUALITY_INDICATOR_HEIGHT_PX),
        );
        let text = crate::ui::components::TextComponent::new(
            text_bounds,
            quality_text,
            crate::ui::TextSize::Small,
        )
        .with_alignment(embedded_graphics::text::Alignment::Center)
        .with_style(Style::new().with_foreground(WHITE));

        container
            .add_child(
                crate::ui::Element::Text(Box::new(text)),
                crate::ui::SizeConstraint::Grow(1),
            )
            .ok();

        container.draw(display)?;

        Ok(())
    }

    /// Draw the graph using custom graph library
    pub(super) fn draw_graph<D>(&mut self, display: &mut D) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb565>,
    {
        // Check if we have enough data to draw a graph (need at least 2 values)
        let value_count = self.data_buffer.value_count();
        if value_count < 2 {
            // Draw empty graph background
            self.graph_bounds
                .into_styled(PrimitiveStyle::with_fill(
                    self.current_quality.background_color(),
                ))
                .draw(display)?;

            let msg = if value_count == 0 {
                "No data available"
            } else {
                "Collecting data..."
            };
            let text_style = MonoTextStyle::new(&FONT_6X10, LIGHT_GRAY);
            Text::with_alignment(
                msg,
                self.graph_bounds.center(),
                text_style,
                Alignment::Center,
            )
            .draw(display)?;
            return Ok(());
        }

        // Get data for current window
        let effective_window_secs = self.effective_window_secs();
        let data = self
            .data_buffer
            .get_window_data(effective_window_secs, self.current_timestamp);

        let window_value_count = data.iter().filter(|(_, value)| value.is_some()).count();
        if window_value_count < 2 {
            // Draw empty graph background
            self.graph_bounds
                .into_styled(PrimitiveStyle::with_fill(
                    self.current_quality.background_color(),
                ))
                .draw(display)?;

            let msg = if window_value_count == 0 {
                "No data in window"
            } else {
                "Collecting data..."
            };
            let text_style = MonoTextStyle::new(&FONT_6X10, LIGHT_GRAY);
            Text::with_alignment(
                msg,
                self.graph_bounds.center(),
                text_style,
                Alignment::Center,
            )
            .draw(display)?;
            return Ok(());
        }

        self.graph
            .set_background(self.current_quality.background_color());

        if self.graph.series_count() == 0 {
            let _ = self.graph.add_series(DataSeries::new());
        }

        let window_start = self.current_timestamp.saturating_sub(effective_window_secs);

        let series_style = SeriesStyle {
            color: self.current_quality.foreground_color(),
            line_width: SERIES_LINE_WIDTH_PX,
            show_points: false,
            fill: Some(
                GradientFill::new(
                    self.current_quality.foreground_color(),
                    self.current_quality.background_color(),
                    GRADIENT_FILL_HEIGHT_PX,
                )
                .with_opacity(GRADIENT_FILL_OPACITY),
            ),
        };

        let _ = self.graph.set_series_style(0, series_style);

        // Missing samples become gap points, so the line breaks there.
        let mut series_points = Vec::with_capacity(data.len());
        for (ts, value) in data.iter() {
            let relative_ts = ts.saturating_sub(window_start) as f32;
            let point = match value {
                Some(stored) => {
                    DataPoint::new(relative_ts, self.sensor.display_value_from_stored(*stored))
                }
                None => DataPoint::gap(relative_ts),
            };
            series_points.push(point);
        }

        let _ = self.graph.set_series_points(0, &series_points);
        let _ = self.graph.set_x_bounds(0.0, effective_window_secs as f32);

        // Set current value display: the latest sample, or the placeholder
        // when it is missing. Round panels show the value above the graph
        // instead.
        if self.round.is_none() {
            let value = self
                .data_buffer
                .latest_value()
                .map(|stored| self.sensor.display_value_from_stored(stored));
            let mut label = String::new();
            let _ = write!(&mut label, "{}", self.sensor.unit());

            self.graph.set_current_value(CurrentValueDisplay {
                value,
                label,
                position: CurrentValuePosition::TopRight {
                    offset_x: CURRENT_VALUE_OFFSET_X_PX,
                    offset_y: CURRENT_VALUE_OFFSET_Y_PX,
                },
                value_style: MonoTextStyle::new(&FONT_10X20, WHITE),
                label_style: MonoTextStyle::new(&FONT_6X10, LIGHT_GRAY),
            });
        }

        // Draw the graph
        self.graph.draw(display)?;

        Ok(())
    }

    /// Draw the statistics bar at the bottom
    fn draw_stats<D>(&mut self, display: &mut D) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb565>,
    {
        // Clear stats area with foreground color
        self.stats_bounds
            .into_styled(PrimitiveStyle::with_fill(COLOR_FOREGROUND))
            .draw(display)?;

        let section_width = self.stats_bounds.size.width / STAT_COUNT as u32;
        let unit = self.sensor.unit();
        // A window without a reading shows the placeholder in every column.
        let stats = self.stats.labelled_values(self.sensor);

        for (column, (label, value)) in stats.into_iter().enumerate() {
            let center_x = self.stats_bounds.top_left.x
                + column as i32 * section_width as i32
                + section_width as i32 / 2;
            let text = stat_text(label, value, unit, section_width);
            self.draw_stat(display, &text, center_x)?;
        }

        Ok(())
    }

    /// Draw one statistic centered on `center_x` in the stats bar.
    fn draw_stat<D>(&self, display: &mut D, text: &StatText, center_x: i32) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb565>,
    {
        match text {
            StatText::Inline(line) => {
                let baseline_y =
                    self.stats_bounds.top_left.y + self.stats_bounds.size.height as i32 / 2;
                Text::with_alignment(
                    line,
                    Point::new(center_x, baseline_y),
                    MonoTextStyle::new(&FONT_6X10, WHITE),
                    Alignment::Center,
                )
                .draw(display)?;
            }
            StatText::Stacked { label, value } => {
                let middle_y = self.stats_bounds.center().y;
                let half_pitch = STATS_STACKED_LINE_PITCH_PX / 2;
                let centered = TextStyleBuilder::new()
                    .alignment(Alignment::Center)
                    .baseline(Baseline::Middle)
                    .build();
                Text::with_text_style(
                    label,
                    Point::new(center_x, middle_y - half_pitch),
                    MonoTextStyle::new(&FONT_6X10, LIGHT_GRAY),
                    centered,
                )
                .draw(display)?;
                Text::with_text_style(
                    value,
                    Point::new(center_x, middle_y + half_pitch),
                    MonoTextStyle::new(&FONT_6X10, WHITE),
                    centered,
                )
                .draw(display)?;
            }
        }
        Ok(())
    }
}

impl Page for TrendPage {
    fn id(&self) -> PageId {
        PageId::TrendPage
    }

    fn title(&self) -> &str {
        self.sensor.name()
    }

    fn on_activate(&mut self) {
        self.mark_dirty();

        // TODO: Request initial data load from storage manager
        // This would require a new PageEvent type or DisplayRequest to fetch
        // historical data from the storage manager based on this page's
        // sensor type and time window preferences.
        // For now, this is handled by the display manager sending the data
        // via DisplayRequest::LoadHistoricalData when the page is created.
    }

    fn on_event(&mut self, event: &PageEvent) -> bool {
        match event {
            PageEvent::RollupEvent(rollup_event) => {
                // Determine if this event is relevant for our time window
                let tier = self.window.preferred_rollup_tier();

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

                // Always update timestamp from the event to keep window sliding forward
                // This ensures get_window_data() uses the correct time reference
                let new_timestamp = match rollup_event.as_ref() {
                    RollupEvent::RawSample(sample) => {
                        self.data_buffer.push_from_raw_sample(sample);
                        sample.timestamp
                    }
                    RollupEvent::Rollup5m(rollup)
                    | RollupEvent::Rollup1h(rollup)
                    | RollupEvent::RollupDaily(rollup) => {
                        self.data_buffer.push_from_rollup(rollup);
                        // Use rollup end time for better accuracy so "now" advances as expected.
                        match rollup_event.as_ref() {
                            RollupEvent::Rollup5m(_) => {
                                rollup.start_ts + TimeWindow::FiveMinutes.duration_secs()
                            }
                            RollupEvent::Rollup1h(_) => {
                                rollup.start_ts + TimeWindow::OneHour.duration_secs()
                            }
                            RollupEvent::RollupDaily(_) => {
                                rollup.start_ts + TimeWindow::OneDay.duration_secs()
                            }
                            RollupEvent::RawSample(_) => rollup.start_ts,
                        }
                    }
                };

                // Only update timestamp if it's newer (monotonically increasing)
                if new_timestamp > self.current_timestamp {
                    self.current_timestamp = new_timestamp;
                }

                // Recalculate statistics with updated timestamp
                self.update_stats();
                self.mark_dirty();
                true
            }
            _ => false,
        }
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        if let TouchEvent::Press(point) = event
            && self.back_touch_bounds().contains(point.to_point())
        {
            return Some(Action::GoBack);
        }
        None
    }

    fn update(&mut self) {
        // Called in UI loop - could be used for animations
    }

    fn draw_page<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
    ) -> Result<(), D::Error> {
        if let Some(frame) = self.round {
            return self.draw_round(display, &frame);
        }

        // Clear background with quality-based color
        self.bounds
            .into_styled(PrimitiveStyle::with_fill(
                self.current_quality.background_color(),
            ))
            .draw(display)?;

        // Draw all sections
        self.draw_header(display)?;
        self.draw_graph(display)?;
        self.draw_stats(display)?;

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

    fn dirty_regions(&self) -> HeaplessVec<DirtyRegion, 8> {
        if self.is_dirty() {
            let mut regions = HeaplessVec::new();
            let _ = regions.push(DirtyRegion::new(self.bounds));
            regions
        } else {
            HeaplessVec::new()
        }
    }
}
