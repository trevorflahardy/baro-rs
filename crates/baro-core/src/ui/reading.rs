//! Text for one sensor reading, shared by every page.
//!
//! A reading is `Option<f32>`: `None` when the sensor is absent or failed.
//! Pages format readings only through [`write_reading`], so a missing value
//! always reads as [`MISSING_READING_TEXT`] and never as a plausible number.

use core::fmt::{self, Write};

/// Drawn in place of a reading the sensor did not deliver. Plain ASCII, so
/// every font (and the ASCII-only monitor log) can show it.
pub const MISSING_READING_TEXT: &str = "--";

/// Write `value` with `precision` fractional digits, or
/// [`MISSING_READING_TEXT`] when it is missing.
pub fn write_reading<W: Write>(out: &mut W, value: Option<f32>, precision: usize) -> fmt::Result {
    match value {
        Some(value) => write!(out, "{value:.precision$}"),
        None => out.write_str(MISSING_READING_TEXT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate alloc;
    use alloc::string::String;

    fn text(value: Option<f32>, precision: usize) -> String {
        let mut out = String::new();
        let _ = write_reading(&mut out, value, precision);
        out
    }

    #[test]
    fn present_readings_use_the_requested_precision() {
        assert_eq!(text(Some(21.46), 1), "21.5");
        assert_eq!(text(Some(708.0), 0), "708");
        assert_eq!(text(Some(0.0), 1), "0.0");
    }

    #[test]
    fn missing_readings_are_a_dash_not_zero() {
        assert_eq!(text(None, 1), MISSING_READING_TEXT);
        assert_eq!(text(None, 0), "--");
    }
}
