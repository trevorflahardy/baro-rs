//! Integer sine and cosine for gauge geometry.
//!
//! Angles are in tenths of a degree, measured clockwise from the positive x
//! axis (screen y grows downward). Results are Q14 fixed point. The table is
//! computed at compile time, so no floating point runs on the device.

use core::f64::consts::PI;

/// Tenths of a degree in one degree.
pub const DECIDEGREES_PER_DEGREE: i32 = 10;
/// Tenths of a degree in a full turn.
pub const FULL_TURN_DECIDEGREES: i32 = 3600;
const QUARTER_TURN_DEGREES: usize = 90;
const HALF_TURN_DECIDEGREES: i32 = FULL_TURN_DECIDEGREES / 2;
const QUARTER_TURN_DECIDEGREES: i32 = FULL_TURN_DECIDEGREES / 4;

/// Fractional bits of the values [`sin_cos`] returns.
pub const TRIG_SHIFT: u32 = 14;
/// Fixed-point one for [`sin_cos`] results.
pub const TRIG_ONE: i32 = 1 << TRIG_SHIFT;

const TAYLOR_TERMS: u32 = 7;
const DEGREES_PER_HALF_TURN: f64 = 180.0;

/// Sine of every whole degree in the first quadrant.
static QUARTER_SINE: [i16; QUARTER_TURN_DEGREES + 1] = build_quarter_sine();

const fn build_quarter_sine() -> [i16; QUARTER_TURN_DEGREES + 1] {
    let mut table = [0i16; QUARTER_TURN_DEGREES + 1];
    let mut degree = 0;
    while degree <= QUARTER_TURN_DEGREES {
        let radians = PI * degree as f64 / DEGREES_PER_HALF_TURN;
        table[degree] = (taylor_sine(radians) * TRIG_ONE as f64 + 0.5) as i16;
        degree += 1;
    }
    table
}

const fn taylor_sine(x: f64) -> f64 {
    let mut term = x;
    let mut sum = x;
    let mut k = 1;
    while k < TAYLOR_TERMS {
        let next_odd = (2 * k) as f64;
        term = -term * x * x / (next_odd * (next_odd + 1.0));
        sum += term;
        k += 1;
    }
    sum
}

/// Sine for an angle within the first quadrant, interpolated between degrees.
fn quarter_sine(decidegrees: i32) -> i32 {
    let degree = (decidegrees / DECIDEGREES_PER_DEGREE) as usize;
    let fraction = decidegrees % DECIDEGREES_PER_DEGREE;
    let low = QUARTER_SINE[degree.min(QUARTER_TURN_DEGREES)] as i32;
    let high = QUARTER_SINE[(degree + 1).min(QUARTER_TURN_DEGREES)] as i32;
    low + (high - low) * fraction / DECIDEGREES_PER_DEGREE
}

/// Sine of an angle in tenths of a degree, Q14.
pub fn sin(decidegrees: i32) -> i32 {
    let angle = decidegrees.rem_euclid(FULL_TURN_DECIDEGREES);
    let (half, sign) = if angle >= HALF_TURN_DECIDEGREES {
        (angle - HALF_TURN_DECIDEGREES, -1)
    } else {
        (angle, 1)
    };
    let quarter = if half > QUARTER_TURN_DECIDEGREES {
        HALF_TURN_DECIDEGREES - half
    } else {
        half
    };
    sign * quarter_sine(quarter)
}

/// Cosine of an angle in tenths of a degree, Q14.
pub fn cos(decidegrees: i32) -> i32 {
    sin(decidegrees + QUARTER_TURN_DECIDEGREES)
}

/// `(sin, cos)` of an angle in tenths of a degree, Q14.
pub fn sin_cos(decidegrees: i32) -> (i32, i32) {
    (sin(decidegrees), cos(decidegrees))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One part in a thousand of full scale.
    const TOLERANCE: i32 = TRIG_ONE / 1000;

    #[test]
    fn cardinal_angles_are_exact() {
        assert_eq!(sin_cos(0), (0, TRIG_ONE));
        assert_eq!(sin_cos(900), (TRIG_ONE, 0));
        assert_eq!(sin_cos(1800), (0, -TRIG_ONE));
        assert_eq!(sin_cos(2700), (-TRIG_ONE, 0));
        assert_eq!(sin_cos(3600), (0, TRIG_ONE));
    }

    #[test]
    fn matches_floating_point_everywhere() {
        for decidegrees in (-FULL_TURN_DECIDEGREES..2 * FULL_TURN_DECIDEGREES).step_by(7) {
            let radians = (decidegrees as f64 / 10.0).to_radians();
            let expected_sin = (radians.sin() * TRIG_ONE as f64).round() as i32;
            let expected_cos = (radians.cos() * TRIG_ONE as f64).round() as i32;
            assert!((sin(decidegrees) - expected_sin).abs() <= TOLERANCE);
            assert!((cos(decidegrees) - expected_cos).abs() <= TOLERANCE);
        }
    }

    #[test]
    fn negative_angles_wrap() {
        assert_eq!(sin(-900), -TRIG_ONE);
        assert_eq!(cos(-1800), -TRIG_ONE);
    }
}
