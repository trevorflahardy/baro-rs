//! The text of the diagnostics page: a [`DeviceStatus`] as label/value rows.
//!
//! A fact nobody has reported reads as [`MISSING_READING_TEXT`], the same as
//! a missing sensor reading.

use core::fmt::{self, Write};

use heapless::{String, Vec};

use crate::diagnostics::{
    DeviceStatus, FrameSummary, MOTION_AXIS_COUNT, MotionReading, SdCardState, WifiLink,
};
use crate::ui::gfx::Font;
use crate::ui::reading::{MISSING_READING_TEXT, write_reading};

/// Rows one section can show.
pub(super) const ROWS_PER_SECTION: usize = 5;

/// Longest value text of a row.
const VALUE_CAPACITY: usize = 24;

pub(super) type ValueText = String<VALUE_CAPACITY>;

/// How a row's value is coloured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    Normal,
    /// Something that needs attention.
    Fault,
    /// Not reported.
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) label: &'static str,
    pub(super) value: ValueText,
    pub(super) tone: Tone,
}

pub(super) type Rows = Vec<Row, ROWS_PER_SECTION>;

const SECS_PER_MINUTE: u64 = 60;
const SECS_PER_HOUR: u64 = 60 * SECS_PER_MINUTE;
const SECS_PER_DAY: u64 = 24 * SECS_PER_HOUR;

const BYTES_PER_KIB: u64 = 1024;
const BYTES_PER_MIB: u64 = 1024 * BYTES_PER_KIB;
const BYTES_PER_GIB: u64 = 1024 * BYTES_PER_MIB;
/// Sizes are shown to one decimal place.
const TENTHS: u64 = 10;

const MILLIVOLTS_PER_VOLT: u16 = 1000;
/// Millivolts per hundredth of a volt.
const MILLIVOLTS_PER_CENTIVOLT: u16 = 10;

/// A row whose value is written by `write`, or missing when there is none.
fn row<T>(
    label: &'static str,
    value: Option<T>,
    is_fault: impl Fn(&T) -> bool,
    write: impl Fn(&mut ValueText, &T) -> fmt::Result,
) -> Row {
    let mut text = ValueText::new();
    let tone = match &value {
        Some(value) => {
            // A value longer than the row holds is cut short.
            let _ = write(&mut text, value);
            if is_fault(value) {
                Tone::Fault
            } else {
                Tone::Normal
            }
        }
        None => {
            let _ = text.push_str(MISSING_READING_TEXT);
            Tone::Missing
        }
    };
    Row {
        label,
        value: text,
        tone,
    }
}

fn never<T>(_: &T) -> bool {
    false
}

fn rows(list: [Row; ROWS_PER_SECTION]) -> Rows {
    list.into_iter().collect()
}

/// "02:03:04", with a day count in front from the second day on.
pub(super) fn write_duration<W: Write>(out: &mut W, secs: u64) -> fmt::Result {
    let days = secs / SECS_PER_DAY;
    if days > 0 {
        write!(out, "{days}d ")?;
    }
    write_clock(out, secs)
}

/// The time of day of `secs` as "16:04:31".
pub(super) fn write_clock<W: Write>(out: &mut W, secs: u64) -> fmt::Result {
    let second_of_day = secs % SECS_PER_DAY;
    write!(
        out,
        "{:02}:{:02}:{:02}",
        second_of_day / SECS_PER_HOUR,
        second_of_day % SECS_PER_HOUR / SECS_PER_MINUTE,
        second_of_day % SECS_PER_MINUTE
    )
}

/// A size in the largest binary unit that keeps it above one: "7.9 MB".
pub(super) fn write_bytes<W: Write>(out: &mut W, bytes: u64) -> fmt::Result {
    let (unit_bytes, unit) = if bytes >= BYTES_PER_GIB {
        (BYTES_PER_GIB, "GB")
    } else if bytes >= BYTES_PER_MIB {
        (BYTES_PER_MIB, "MB")
    } else {
        return write!(out, "{} kB", bytes / BYTES_PER_KIB);
    };
    let tenths = bytes * TENTHS / unit_bytes;
    write!(out, "{}.{} {unit}", tenths / TENTHS, tenths % TENTHS)
}

/// Firmware, uptime, reset reason, battery and how many sensors answer.
pub(super) fn device_rows(status: &DeviceStatus) -> Rows {
    rows([
        row(
            "Firmware",
            status.firmware_version,
            never,
            |out, version| out.write_str(version),
        ),
        row("Uptime", status.uptime_secs, never, |out, secs| {
            write_duration(out, *secs)
        }),
        row(
            "Reset",
            status.reset_cause,
            |cause| cause.is_fault(),
            |out, cause| out.write_str(cause.label()),
        ),
        row(
            "Battery",
            status.battery,
            |battery| battery.is_low(),
            |out, battery| {
                let volts = battery.millivolts / MILLIVOLTS_PER_VOLT;
                let centivolts =
                    battery.millivolts % MILLIVOLTS_PER_VOLT / MILLIVOLTS_PER_CENTIVOLT;
                write!(out, "{}%  {volts}.{centivolts:02} V", battery.percent)
            },
        ),
        row(
            "Sensors",
            status.sensors,
            |count| count.answering < count.total,
            |out, count| write!(out, "{} of {}", count.answering, count.total),
        ),
    ])
}

/// SD card, Wi-Fi, address, time source and the time.
pub(super) fn links_rows(status: &DeviceStatus) -> Rows {
    let address = match status.wifi {
        Some(WifiLink::Connected { ipv4 }) => ipv4,
        _ => None,
    };
    rows([
        row(
            "SD card",
            status.sd_card,
            |card| !matches!(card, SdCardState::Ready { .. }),
            |out, card| match card {
                SdCardState::Missing => out.write_str("No card"),
                SdCardState::Ready { size_bytes } => write_bytes(out, *size_bytes),
                SdCardState::StorageFailed => out.write_str("Storage failed"),
                SdCardState::NoClock => out.write_str("No clock"),
            },
        ),
        row("Wi-Fi", status.wifi, never, |out, wifi| {
            out.write_str(match wifi {
                WifiLink::NotConfigured => "Not set up",
                WifiLink::Offline => "Offline",
                WifiLink::Connected { .. } => "Connected",
            })
        }),
        row("IP", address, never, |out, [a, b, c, d]| {
            write!(out, "{a}.{b}.{c}.{d}")
        }),
        row("Time from", status.time, never, |out, fix| {
            out.write_str(fix.source.label())
        }),
        row("UTC", status.unix_time(), never, |out, secs| {
            write_clock(out, *secs)
        }),
    ])
}

/// "18 ms", followed by the slowest of the last logged interval.
fn write_frame_time(
    out: &mut ValueText,
    last_millis: u32,
    interval_max_millis: Option<u32>,
) -> fmt::Result {
    write!(out, "{last_millis} ms")?;
    match interval_max_millis {
        Some(max) => write!(out, ", max {max}"),
        None => Ok(()),
    }
}

/// Timing of the last frame and free memory.
pub(super) fn performance_rows(status: &DeviceStatus) -> Rows {
    let interval_max = |pick: fn(&FrameSummary) -> u32| {
        status
            .frames
            .and_then(|frames| frames.interval)
            .map(|summary| pick(&summary))
    };
    rows([
        row("Draw", status.frames, never, |out, frames| {
            let max = interval_max(|summary| summary.draw_max_millis);
            write_frame_time(out, frames.last.draw_millis(), max)
        }),
        row("Flush", status.frames, never, |out, frames| {
            let max = interval_max(|summary| summary.flush_max_millis);
            write_frame_time(out, frames.last.flush_millis(), max)
        }),
        row(
            "Box sent",
            status.frames,
            never,
            |out, frames| match frames.last.flushed {
                Some(size) => write!(out, "{}x{}", size.width, size.height),
                None => out.write_str("none"),
            },
        ),
        row("Heap free", status.heap, never, |out, heap| {
            write_bytes(out, u64::from(heap.free_bytes))
        }),
        row("Internal", status.heap, never, |out, heap| {
            write_bytes(out, u64::from(heap.internal_free_bytes))
        }),
    ])
}

/// Names of the motion axes, in the order a [`MotionReading`] holds them.
const MOTION_AXIS_NAMES: [&str; MOTION_AXIS_COUNT] = ["X", "Y", "Z"];
/// Fractional digits of an acceleration in g.
const ACCELERATION_PRECISION: usize = 2;
/// Fractional digits of an angular rate in degrees per second.
const ANGULAR_RATE_PRECISION: usize = 1;

/// One axis of the motion table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MotionRow {
    pub(super) axis: &'static str,
    /// Acceleration along the axis in g.
    pub(super) acceleration: ValueText,
    /// Angular rate around the axis in degrees per second.
    pub(super) angular_rate: ValueText,
    pub(super) tone: Tone,
}

/// `value` with `precision` fractional digits. A value that rounds to zero
/// is written without a sign, so a reading resting at zero does not flicker
/// between "0.0" and "-0.0".
fn motion_text(value: Option<f32>, precision: usize) -> ValueText {
    let mut text = ValueText::new();
    // Every reading the sensor can give fits the row.
    let _ = write_reading(&mut text, value, precision);
    let rounds_to_zero = value.is_some() && !text.contains(|ch| ('1'..='9').contains(&ch));
    match text.strip_prefix('-') {
        Some(unsigned) if rounds_to_zero => {
            let mut zero = ValueText::new();
            let _ = zero.push_str(unsigned);
            zero
        }
        _ => text,
    }
}

/// Acceleration and angular rate of each axis; every cell is missing while
/// there is no reading.
pub(super) fn motion_rows(motion: Option<&MotionReading>) -> [MotionRow; MOTION_AXIS_COUNT] {
    core::array::from_fn(|axis| MotionRow {
        axis: MOTION_AXIS_NAMES[axis],
        acceleration: motion_text(
            motion.map(|reading| reading.acceleration_g[axis]),
            ACCELERATION_PRECISION,
        ),
        angular_rate: motion_text(
            motion.map(|reading| reading.angular_rate_dps[axis]),
            ANGULAR_RATE_PRECISION,
        ),
        tone: if motion.is_some() {
            Tone::Normal
        } else {
            Tone::Missing
        },
    })
}

/// Split `text` into lines no wider than `max_width_px` in `font`, breaking
/// after a space where one is near and anywhere otherwise (a source path has
/// none). Text beyond `N` lines is left out.
pub(super) fn wrap<'a, const N: usize>(
    text: &'a str,
    font: &Font,
    max_width_px: u32,
) -> Vec<&'a str, N> {
    let mut lines = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let mut width = 0;
        let mut fit_end = 0;
        let mut break_after_space = None;
        for (offset, ch) in rest.char_indices() {
            width += font.text_width(ch.encode_utf8(&mut [0; 4]));
            if width > max_width_px && fit_end > 0 {
                break;
            }
            fit_end = offset + ch.len_utf8();
            if ch == ' ' {
                break_after_space = Some(fit_end);
            }
        }
        let end = match break_after_space {
            Some(space_end) if fit_end < rest.len() => space_end,
            _ => fit_end,
        };
        let (line, remainder) = rest.split_at(end);
        if lines.push(line.trim_end()).is_err() {
            break;
        }
        rest = remainder.trim_start();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::{
        FrameReport, FrameSample, HeapUsage, ResetCause, SensorCount, TimeFix, TimeSource,
    };
    use crate::power::BatteryStatus;
    use crate::ui::styling::TypeScale;
    use embedded_graphics::prelude::Size;

    extern crate alloc;
    use alloc::string::String as HeapString;

    fn value<'a>(rows: &'a Rows, label: &str) -> &'a Row {
        rows.iter()
            .find(|row| row.label == label)
            .expect("the section has this row")
    }

    #[test]
    fn nothing_reported_reads_as_missing_in_every_row() {
        let status = DeviceStatus::unknown();
        for rows in [
            device_rows(&status),
            links_rows(&status),
            performance_rows(&status),
        ] {
            assert_eq!(rows.len(), ROWS_PER_SECTION);
            for row in &rows {
                assert_eq!(row.value.as_str(), MISSING_READING_TEXT, "{}", row.label);
                assert_eq!(row.tone, Tone::Missing);
            }
        }
    }

    #[test]
    fn the_device_section_names_what_the_device_is_doing() {
        let mut status = DeviceStatus::unknown();
        status.firmware_version = Some("0.4.0");
        status.uptime_secs = Some(SECS_PER_DAY + 2 * SECS_PER_HOUR + 3 * SECS_PER_MINUTE + 4);
        status.reset_cause = Some(ResetCause::Panic);
        status.battery = BatteryStatus::from_cell_millivolts(3_997);
        status.sensors = Some(SensorCount {
            answering: 4,
            total: 5,
        });

        let rows = device_rows(&status);
        assert_eq!(value(&rows, "Firmware").value.as_str(), "0.4.0");
        assert_eq!(value(&rows, "Uptime").value.as_str(), "1d 02:03:04");
        assert_eq!(value(&rows, "Reset").value.as_str(), "panic");
        assert_eq!(value(&rows, "Reset").tone, Tone::Fault);
        assert_eq!(value(&rows, "Battery").value.as_str(), "82%  3.99 V");
        assert_eq!(value(&rows, "Sensors").value.as_str(), "4 of 5");
        assert_eq!(value(&rows, "Sensors").tone, Tone::Fault);
    }

    #[test]
    fn the_links_section_shows_card_network_and_time() {
        let mut status = DeviceStatus::unknown();
        status.sd_card = Some(SdCardState::Ready {
            size_bytes: 32 * BYTES_PER_GIB - BYTES_PER_GIB / 4,
        });
        status.wifi = Some(WifiLink::Connected {
            ipv4: Some([192, 168, 1, 20]),
        });
        status.uptime_secs = Some(100);
        status.time = Some(TimeFix {
            source: TimeSource::Rtc,
            unix_secs: (16 * SECS_PER_HOUR + 4 * SECS_PER_MINUTE) as u32,
            uptime_secs: 69,
        });

        let rows = links_rows(&status);
        assert_eq!(value(&rows, "SD card").value.as_str(), "31.7 GB");
        assert_eq!(value(&rows, "Wi-Fi").value.as_str(), "Connected");
        assert_eq!(value(&rows, "IP").value.as_str(), "192.168.1.20");
        assert_eq!(value(&rows, "Time from").value.as_str(), "DS3231");
        assert_eq!(value(&rows, "UTC").value.as_str(), "16:04:31");
    }

    #[test]
    fn a_missing_card_is_a_fault_and_an_offline_device_has_no_address() {
        let mut status = DeviceStatus::unknown();
        status.sd_card = Some(SdCardState::Missing);
        status.wifi = Some(WifiLink::Offline);

        let rows = links_rows(&status);
        assert_eq!(value(&rows, "SD card").value.as_str(), "No card");
        assert_eq!(value(&rows, "SD card").tone, Tone::Fault);
        assert_eq!(value(&rows, "Wi-Fi").tone, Tone::Normal);
        assert_eq!(value(&rows, "IP").value.as_str(), MISSING_READING_TEXT);
    }

    #[test]
    fn the_performance_section_shows_the_last_frame_and_free_memory() {
        let mut status = DeviceStatus::unknown();
        let last = FrameSample {
            draw_micros: 18_200,
            flush_micros: 41_700,
            flushed: Some(Size::new(466, 466)),
        };
        status.frames = Some(FrameReport {
            last,
            interval: None,
        });
        status.heap = Some(HeapUsage {
            used_bytes: 900_000,
            free_bytes: 7_400_000,
            internal_free_bytes: 23_000,
        });

        let rows = performance_rows(&status);
        assert_eq!(value(&rows, "Draw").value.as_str(), "18 ms");
        assert_eq!(value(&rows, "Flush").value.as_str(), "42 ms");
        assert_eq!(value(&rows, "Box sent").value.as_str(), "466x466");
        assert_eq!(value(&rows, "Heap free").value.as_str(), "7.0 MB");
        assert_eq!(value(&rows, "Internal").value.as_str(), "22 kB");

        status.frames = Some(FrameReport {
            last,
            interval: Some(FrameSummary {
                frames: 4,
                draw_avg_millis: 20,
                draw_max_millis: 31,
                flush_avg_millis: 50,
                flush_max_millis: 88,
                largest_box: last.flushed,
            }),
        });
        let rows = performance_rows(&status);
        assert_eq!(value(&rows, "Draw").value.as_str(), "18 ms, max 31");
        assert_eq!(value(&rows, "Flush").value.as_str(), "42 ms, max 88");
    }

    #[test]
    fn the_motion_table_gives_each_axis_in_g_and_degrees_per_second() {
        let reading = MotionReading {
            acceleration_g: [0.018, -0.044, 0.996],
            angular_rate_dps: [5.63, -6.06, 250.0],
        };
        let rows = motion_rows(Some(&reading));
        let texts = rows.iter().map(|row| {
            (
                row.axis,
                row.acceleration.as_str(),
                row.angular_rate.as_str(),
            )
        });
        assert!(texts.eq([
            ("X", "0.02", "5.6"),
            ("Y", "-0.04", "-6.1"),
            ("Z", "1.00", "250.0"),
        ]));
        assert!(rows.iter().all(|row| row.tone == Tone::Normal));
    }

    #[test]
    fn a_motion_value_that_rounds_to_zero_has_no_sign() {
        assert_eq!(motion_text(Some(-0.004), 2).as_str(), "0.00");
        assert_eq!(motion_text(Some(-0.04), 1).as_str(), "0.0");
        assert_eq!(motion_text(Some(-0.006), 2).as_str(), "-0.01");
        assert_eq!(motion_text(Some(-10.0), 1).as_str(), "-10.0");
    }

    #[test]
    fn the_motion_table_is_missing_without_a_reading() {
        for row in motion_rows(None) {
            assert_eq!(row.acceleration.as_str(), MISSING_READING_TEXT);
            assert_eq!(row.angular_rate.as_str(), MISSING_READING_TEXT);
            assert_eq!(row.tone, Tone::Missing);
        }
    }

    #[test]
    fn wrapped_lines_fit_and_lose_nothing() {
        let font = TypeScale::LARGE.caption;
        let text =
            "crates/baro-firmware/src/bin/main.rs:412: called `Option::unwrap()` on a `None` value";
        let max_width = 300;
        let lines: Vec<&str, 8> = wrap(text, font, max_width);
        assert!(lines.len() > 1);
        for line in &lines {
            assert!(font.text_width(line) <= max_width, "{line}");
        }
        let squeeze = |text: &str| text.chars().filter(|ch| *ch != ' ').collect::<HeapString>();
        let joined: HeapString = lines.iter().map(|line| squeeze(line)).collect();
        assert_eq!(joined, squeeze(text));
    }

    #[test]
    fn wrapping_stops_at_the_line_limit() {
        let font = TypeScale::LARGE.caption;
        let lines: Vec<&str, 2> = wrap("aaaa bbbb cccc dddd eeee ffff", font, 60);
        assert_eq!(lines.len(), 2);
    }
}
