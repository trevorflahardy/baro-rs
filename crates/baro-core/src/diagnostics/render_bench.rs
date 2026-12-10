//! Render benchmark: how long each stage of a frame takes on the device.
//!
//! The display manager redraws the page on screen a number of times and
//! times every stage of every frame; this module reduces those times to a
//! [`RenderBenchReport`]. The fastest and the median frame are reported, not
//! the average: a debug probe that polls the device halts it for a moment,
//! and a frame it lands in would skew an average.
//!
//! The display manager only runs a benchmark with the `render-bench` cargo
//! feature, which the firmware's `debug-mailbox` feature turns on; release
//! images carry neither.

use core::fmt;

#[cfg(feature = "render-bench")]
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
#[cfg(feature = "render-bench")]
use embassy_sync::signal::Signal;

use crate::diagnostics::render_profile::ProfileReport;

/// Most frames one benchmark draws.
pub const MAX_BENCH_FRAMES: usize = 32;

/// The report of the last benchmark the display manager ran, for whoever
/// asked for it.
#[cfg(feature = "render-bench")]
pub static RENDER_BENCH_REPORT: Signal<CriticalSectionRawMutex, RenderBenchReport> = Signal::new();

/// Time one stage took over the frames of a benchmark.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StageTiming {
    pub min_micros: u32,
    pub median_micros: u32,
}

impl StageTiming {
    /// Reduce the samples of one stage; sorts them in place. No samples
    /// read as zero.
    pub fn of(samples: &mut [u32]) -> Self {
        samples.sort_unstable();
        Self {
            min_micros: samples.first().copied().unwrap_or_default(),
            median_micros: samples.get(samples.len() / 2).copied().unwrap_or_default(),
        }
    }
}

impl fmt::Display for StageTiming {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "min {} us median {} us",
            self.min_micros, self.median_micros
        )
    }
}

/// The stages of drawing the page on screen again and sending it whole.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RenderBenchReport {
    pub frames: u32,
    /// Filling the frame with the background colour.
    pub clear: StageTiming,
    /// The page drawing itself onto the cleared frame.
    pub page_draw: StageTiming,
    /// Comparing the drawn frame with the one the panel shows, when nothing
    /// changed: what a redraw that changes nothing costs before it sends
    /// nothing.
    pub compare: StageTiming,
    /// Sending every pixel of the frame to the panel.
    pub send_whole: StageTiming,
    /// Where the cycles of those frames went, per frame; only with the
    /// `render-profile` feature.
    pub profile: Option<ProfileReport>,
}

impl fmt::Display for RenderBenchReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "frames      {}", self.frames)?;
        writeln!(f, "clear       {}", self.clear)?;
        writeln!(f, "page draw   {}", self.page_draw)?;
        writeln!(f, "compare     {}", self.compare)?;
        writeln!(f, "send whole  {}", self.send_whole)?;
        match &self.profile {
            Some(profile) => write!(f, "{}", profile),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate alloc;
    use alloc::string::ToString;

    use crate::diagnostics::debug_command::DATA_BYTES;
    use crate::diagnostics::render_profile::{ProfileTotals, Section};

    #[test]
    fn a_stage_reports_its_fastest_and_its_median_frame() {
        let mut samples = [900, 100, 300, 200, 50_000];
        assert_eq!(
            StageTiming::of(&mut samples),
            StageTiming {
                min_micros: 100,
                median_micros: 300
            }
        );
    }

    #[test]
    fn a_stage_without_samples_reads_as_zero() {
        assert_eq!(StageTiming::of(&mut []), StageTiming::default());
    }

    #[test]
    fn the_report_reads_as_one_line_per_stage() {
        let stage = |min_micros, median_micros| StageTiming {
            min_micros,
            median_micros,
        };
        let report = RenderBenchReport {
            frames: 8,
            clear: stage(1, 2),
            page_draw: stage(3, 4),
            compare: stage(5, 6),
            send_whole: stage(7, 8),
            profile: None,
        };
        assert_eq!(
            report.to_string(),
            "frames      8\n\
             clear       min 1 us median 2 us\n\
             page draw   min 3 us median 4 us\n\
             compare     min 5 us median 6 us\n\
             send whole  min 7 us median 8 us\n"
        );
    }

    #[test]
    fn the_largest_report_with_its_profile_fits_the_mailbox_buffer() {
        let stage = StageTiming {
            min_micros: u32::MAX,
            median_micros: u32::MAX,
        };
        let mut totals = ProfileTotals::default();
        for section in Section::ALL {
            totals.record(section, u32::MAX);
        }
        let report = RenderBenchReport {
            frames: u32::MAX,
            clear: stage,
            page_draw: stage,
            compare: stage,
            send_whole: stage,
            profile: Some(totals.per_frame(1, 1)),
        };
        assert!(report.to_string().len() <= DATA_BYTES);
    }
}
