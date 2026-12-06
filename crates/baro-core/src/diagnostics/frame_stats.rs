//! Frame timing: how long a page takes to draw and to reach the panel.
//!
//! The display manager measures each frame and feeds it to a [`FrameWindow`],
//! which is summarised and logged at an interval instead of every frame.
//! Nothing here reads a clock, so it is tested on the host.

use core::fmt;

use embedded_graphics::prelude::Size;

const MICROS_PER_MILLI: u32 = 1_000;

/// Round microseconds to whole milliseconds.
const fn to_millis(micros: u32) -> u32 {
    (micros + MICROS_PER_MILLI / 2) / MICROS_PER_MILLI
}

/// Timing of one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSample {
    /// Clearing the framebuffer and drawing the page into it.
    pub draw_micros: u32,
    /// Finding what changed and sending it to the panel.
    pub flush_micros: u32,
    /// Size of the box sent to the panel; `None` when the frame changed
    /// nothing and nothing was sent.
    pub flushed: Option<Size>,
}

impl FrameSample {
    pub const fn draw_millis(&self) -> u32 {
        to_millis(self.draw_micros)
    }

    pub const fn flush_millis(&self) -> u32 {
        to_millis(self.flush_micros)
    }
}

/// Frames of one logging interval, reduced to what the log line needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSummary {
    pub frames: u32,
    pub draw_avg_millis: u32,
    pub draw_max_millis: u32,
    pub flush_avg_millis: u32,
    pub flush_max_millis: u32,
    /// The box with the most pixels sent in the interval.
    pub largest_box: Option<Size>,
}

impl fmt::Display for FrameSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "frames {}, draw avg {} ms max {} ms, flush avg {} ms max {} ms, largest box ",
            self.frames,
            self.draw_avg_millis,
            self.draw_max_millis,
            self.flush_avg_millis,
            self.flush_max_millis
        )?;
        match self.largest_box {
            Some(size) => write!(f, "{}x{}", size.width, size.height),
            None => f.write_str("none"),
        }
    }
}

/// Accumulates frames until the next summary.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameWindow {
    frames: u32,
    draw_sum_micros: u64,
    draw_max_micros: u32,
    flush_sum_micros: u64,
    flush_max_micros: u32,
    largest_box: Option<Size>,
}

fn pixel_count(size: Size) -> u64 {
    u64::from(size.width) * u64::from(size.height)
}

impl FrameWindow {
    pub const fn new() -> Self {
        Self {
            frames: 0,
            draw_sum_micros: 0,
            draw_max_micros: 0,
            flush_sum_micros: 0,
            flush_max_micros: 0,
            largest_box: None,
        }
    }

    pub fn record(&mut self, sample: FrameSample) {
        self.frames = self.frames.saturating_add(1);
        self.draw_sum_micros += u64::from(sample.draw_micros);
        self.draw_max_micros = self.draw_max_micros.max(sample.draw_micros);
        self.flush_sum_micros += u64::from(sample.flush_micros);
        self.flush_max_micros = self.flush_max_micros.max(sample.flush_micros);
        if let Some(flushed) = sample.flushed
            && self
                .largest_box
                .is_none_or(|largest| pixel_count(flushed) > pixel_count(largest))
        {
            self.largest_box = Some(flushed);
        }
    }

    /// The frames recorded so far, or `None` when there are none.
    pub fn summary(&self) -> Option<FrameSummary> {
        if self.frames == 0 {
            return None;
        }
        let average = |sum_micros: u64| {
            let micros = sum_micros / u64::from(self.frames);
            to_millis(u32::try_from(micros).unwrap_or(u32::MAX))
        };
        Some(FrameSummary {
            frames: self.frames,
            draw_avg_millis: average(self.draw_sum_micros),
            draw_max_millis: to_millis(self.draw_max_micros),
            flush_avg_millis: average(self.flush_sum_micros),
            flush_max_millis: to_millis(self.flush_max_micros),
            largest_box: self.largest_box,
        })
    }

    /// Summarise the frames recorded so far and start over.
    pub fn take_summary(&mut self) -> Option<FrameSummary> {
        let summary = self.summary();
        *self = Self::new();
        summary
    }
}

/// What the diagnostics page shows about rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameReport {
    /// The most recent frame.
    pub last: FrameSample,
    /// The last interval that was logged; before the first, the frames so
    /// far.
    pub interval: Option<FrameSummary>,
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate alloc;
    use alloc::string::ToString;

    fn frame(draw_micros: u32, flush_micros: u32, flushed: Option<Size>) -> FrameSample {
        FrameSample {
            draw_micros,
            flush_micros,
            flushed,
        }
    }

    #[test]
    fn an_empty_window_has_no_summary() {
        assert_eq!(FrameWindow::new().summary(), None);
    }

    #[test]
    fn a_window_reports_count_average_maximum_and_largest_box() {
        let mut window = FrameWindow::new();
        window.record(frame(10_000, 40_000, Some(Size::new(100, 20))));
        window.record(frame(20_000, 80_000, Some(Size::new(466, 466))));
        window.record(frame(30_000, 0, None));

        let summary = window.summary().expect("three frames were recorded");
        assert_eq!(summary.frames, 3);
        assert_eq!(summary.draw_avg_millis, 20);
        assert_eq!(summary.draw_max_millis, 30);
        assert_eq!(summary.flush_avg_millis, 40);
        assert_eq!(summary.flush_max_millis, 80);
        assert_eq!(summary.largest_box, Some(Size::new(466, 466)));
    }

    #[test]
    fn the_largest_box_is_the_one_with_the_most_pixels() {
        let mut window = FrameWindow::new();
        window.record(frame(0, 0, Some(Size::new(400, 2))));
        window.record(frame(0, 0, Some(Size::new(40, 40))));
        let summary = window.summary().expect("two frames were recorded");
        assert_eq!(summary.largest_box, Some(Size::new(40, 40)));
    }

    #[test]
    fn taking_the_summary_starts_a_new_window() {
        let mut window = FrameWindow::new();
        window.record(frame(1_000, 1_000, None));
        assert!(window.take_summary().is_some());
        assert_eq!(window.summary(), None);
    }

    #[test]
    fn the_summary_reads_as_one_log_line() {
        let mut window = FrameWindow::new();
        window.record(frame(18_400, 42_600, Some(Size::new(466, 466))));
        let line = window.summary().expect("one frame").to_string();
        assert_eq!(
            line,
            "frames 1, draw avg 18 ms max 18 ms, flush avg 43 ms max 43 ms, largest box 466x466"
        );
    }

    #[test]
    fn durations_round_to_the_nearest_millisecond() {
        let sample = frame(1_499, 1_500, None);
        assert_eq!(sample.draw_millis(), 1);
        assert_eq!(sample.flush_millis(), 2);
    }
}
