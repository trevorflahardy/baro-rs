//! Turns a window of samples into the curves the trend graph strokes.
//!
//! Samples are mapped into the plot rectangle in sixteenths of a pixel.
//! Missing samples split the series into separate runs so a gap is drawn as
//! a gap. Runs with few samples are rounded with a Catmull-Rom spline, which
//! passes through every sample, so sparse data still reads as a curve.

use alloc::vec::Vec;

use embedded_graphics::primitives::Rectangle;

use crate::ui::gfx::{CurvePoint, SUBPIXELS_PER_PX};

use super::constants::DataPoint;

/// Share of the plot height kept clear above the highest and below the
/// lowest sample, in percent.
const VERTICAL_PADDING_PERCENT: i32 = 12;
const PERCENT: i32 = 100;

/// Runs are smoothed until they have about one point per this many pixels.
const SMOOTH_TARGET_PX_PER_POINT: usize = 4;
/// Most points inserted between two samples.
const MAX_SUBDIVISIONS: usize = 16;

/// Fixed-point one for the spline parameter.
const SPLINE_SHIFT: u32 = 8;
const SPLINE_ONE: i64 = 1 << SPLINE_SHIFT;

/// One unbroken stretch of the series, ready to stroke.
pub(super) type Run = Vec<CurvePoint>;

/// Map `data` (ordered by time) into `plot`. `window_start..=now` spans the
/// plot's width and the samples' own range its height.
pub(super) fn build_runs(
    data: &[DataPoint],
    window_start: u32,
    window_secs: u32,
    plot: Rectangle,
) -> Vec<Run> {
    let values = data.iter().filter_map(|(_, value)| *value);
    let (Some(low), Some(high)) = (values.clone().min(), values.max()) else {
        return Vec::new();
    };

    let width = plot.size.width as i64 * SUBPIXELS_PER_PX as i64;
    let height = plot.size.height as i32 * SUBPIXELS_PER_PX;
    let padding = height * VERTICAL_PADDING_PERCENT / PERCENT;
    let left = plot.top_left.x * SUBPIXELS_PER_PX;
    let top = plot.top_left.y * SUBPIXELS_PER_PX;
    let span = (high as i64 - low as i64).max(1);
    let usable = (height - 2 * padding) as i64;
    let flat = high == low;

    let place = |timestamp: u32, value: i32| {
        let elapsed = timestamp.saturating_sub(window_start).min(window_secs) as i64;
        let x = left + (elapsed * width / window_secs.max(1) as i64) as i32;
        let y = if flat {
            top + height / 2
        } else {
            let above_low = value as i64 - low as i64;
            top + height - padding - (above_low * usable / span) as i32
        };
        CurvePoint { x, y }
    };

    let mut runs: Vec<Run> = Vec::new();
    let mut current = Run::new();
    for (timestamp, value) in data {
        match value {
            Some(value) => current.push(place(*timestamp, *value)),
            None => finish_run(&mut runs, &mut current),
        }
    }
    finish_run(&mut runs, &mut current);

    let bounds = (top, top + height);
    runs.into_iter()
        .map(|run| smooth(&run, plot.size.width as usize, bounds))
        .collect()
}

/// Close the run being collected; a single isolated sample cannot be stroked.
fn finish_run(runs: &mut Vec<Run>, current: &mut Run) {
    if current.len() >= 2 {
        runs.push(core::mem::take(current));
    } else {
        current.clear();
    }
}

/// Insert spline points between the samples of a sparse run. Dense runs are
/// returned as they are.
fn smooth(run: &[CurvePoint], plot_width_px: usize, (min_y, max_y): (i32, i32)) -> Run {
    let wanted_points = plot_width_px / SMOOTH_TARGET_PX_PER_POINT;
    let subdivisions = (wanted_points / run.len().max(1)).min(MAX_SUBDIVISIONS);
    if subdivisions < 2 || run.len() < 3 {
        return run.to_vec();
    }

    let last = run.len() - 1;
    let mut out = Run::with_capacity(last * subdivisions + 1);
    for index in 0..last {
        let before = run[index.saturating_sub(1)];
        let from = run[index];
        let to = run[index + 1];
        let after = run[(index + 2).min(last)];
        for step in 0..subdivisions {
            let t = step as i64 * SPLINE_ONE / subdivisions as i64;
            let y = catmull_rom(before.y, from.y, to.y, after.y, t);
            out.push(CurvePoint {
                x: from.x + ((to.x - from.x) as i64 * t / SPLINE_ONE) as i32,
                y: y.clamp(min_y, max_y),
            });
        }
    }
    out.push(run[last]);
    out
}

/// Catmull-Rom interpolation between `p1` and `p2` at `t` (Q8).
fn catmull_rom(p0: i32, p1: i32, p2: i32, p3: i32, t: i64) -> i32 {
    let (p0, p1, p2, p3) = (p0 as i64, p1 as i64, p2 as i64, p3 as i64);
    let t2 = t * t;
    let t3 = t2 * t;
    let linear = ((p2 - p0) * t) << (2 * SPLINE_SHIFT);
    let quadratic = ((2 * p0 - 5 * p1 + 4 * p2 - p3) * t2) << SPLINE_SHIFT;
    let cubic = (3 * p1 - p0 - 3 * p2 + p3) * t3;
    (p1 + ((linear + quadratic + cubic) >> (3 * SPLINE_SHIFT + 1))) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_graphics::prelude::*;

    const PLOT: Rectangle = Rectangle::new(Point::new(40, 100), Size::new(200, 80));
    const WINDOW_SECS: u32 = 100;

    fn px(sub: i32) -> i32 {
        sub / SUBPIXELS_PER_PX
    }

    #[test]
    fn samples_span_the_plot() {
        let data = [(0, Some(10)), (50, Some(30)), (100, Some(20))];
        let runs = build_runs(&data, 0, WINDOW_SECS, PLOT);
        assert_eq!(runs.len(), 1);
        let run = &runs[0];
        let first = run.first().expect("run has points");
        let last = run.last().expect("run has points");
        assert_eq!(px(first.x), 40);
        assert_eq!(px(last.x), 240);
        // The lowest sample sits near the bottom, the highest near the top.
        assert!(px(first.y) > 160 && px(first.y) <= 180);
        let highest = run
            .iter()
            .map(|point| point.y)
            .min()
            .expect("run has points");
        assert!(px(highest) >= 100 && px(highest) < 115);
    }

    #[test]
    fn every_point_stays_inside_the_plot_and_x_never_goes_back() {
        let data = [
            (0, Some(0)),
            (20, Some(1000)),
            (40, Some(0)),
            (60, Some(1000)),
            (100, Some(0)),
        ];
        let runs = build_runs(&data, 0, WINDOW_SECS, PLOT);
        for run in &runs {
            assert!(run.len() > data.len(), "sparse runs are smoothed");
            assert!(run.windows(2).all(|pair| pair[0].x <= pair[1].x));
            for point in run {
                assert!((100..=180).contains(&px(point.y)));
                assert!((40..=240).contains(&px(point.x)));
            }
        }
    }

    #[test]
    fn smoothing_passes_through_the_samples() {
        let data = [(0, Some(5)), (50, Some(50)), (100, Some(20))];
        let plain: Vec<CurvePoint> = {
            let dense: Vec<DataPoint> = data.to_vec();
            build_runs(
                &dense,
                0,
                WINDOW_SECS,
                Rectangle::new(PLOT.top_left, Size::new(4, 80)),
            )
            .remove(0)
        };
        let smoothed = build_runs(&data, 0, WINDOW_SECS, PLOT).remove(0);
        let peak_plain = plain.iter().map(|point| point.y).min().expect("points");
        let peak_smoothed = smoothed.iter().map(|point| point.y).min().expect("points");
        assert!((peak_plain - peak_smoothed).abs() <= SUBPIXELS_PER_PX);
    }

    #[test]
    fn missing_samples_split_the_series() {
        let data = [
            (0, Some(1)),
            (10, Some(2)),
            (20, None),
            (30, Some(3)),
            (40, None),
            (50, Some(4)),
            (60, Some(5)),
        ];
        let runs = build_runs(&data, 0, WINDOW_SECS, PLOT);
        assert_eq!(runs.len(), 2, "the lone sample between gaps is dropped");
    }

    #[test]
    fn a_flat_series_runs_through_the_middle() {
        let data = [(0, Some(7)), (100, Some(7))];
        let runs = build_runs(&data, 0, WINDOW_SECS, PLOT);
        assert!(runs[0].iter().all(|point| px(point.y) == 140));
    }

    #[test]
    fn no_values_no_runs() {
        assert!(build_runs(&[(0, None), (10, None)], 0, WINDOW_SECS, PLOT).is_empty());
        assert!(build_runs(&[], 0, WINDOW_SECS, PLOT).is_empty());
    }
}
