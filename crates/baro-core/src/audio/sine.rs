//! One cycle of a sine wave as a lookup table, computed at compile time so
//! the synthesiser needs no floating point at run time.

use core::f64::consts::{FRAC_PI_2, PI, TAU};

/// log2 of the table length: the top bits of a 32-bit phase index it.
const SINE_TABLE_BITS: u32 = 8;

/// Entries in one cycle.
const SINE_TABLE_LEN: usize = 1 << SINE_TABLE_BITS;

/// Shift that turns a 32-bit phase accumulator into a table index.
pub(super) const PHASE_TO_INDEX_SHIFT: u32 = u32::BITS - SINE_TABLE_BITS;

/// Peak value of the table; symmetric so negation never overflows.
pub(super) const SINE_PEAK: i32 = i16::MAX as i32;

/// Taylor-series terms used to build the table. On the reduced range
/// [-pi/2, pi/2] six terms are accurate to about 1e-6, far below one LSB.
const TAYLOR_TERMS: u32 = 6;

/// One cycle of sine, scaled to [`SINE_PEAK`].
pub(super) static SINE_TABLE: [i16; SINE_TABLE_LEN] = build_sine_table();

const fn build_sine_table() -> [i16; SINE_TABLE_LEN] {
    let mut table = [0i16; SINE_TABLE_LEN];
    let mut index = 0;
    while index < SINE_TABLE_LEN {
        let angle = TAU * index as f64 / SINE_TABLE_LEN as f64;
        table[index] = round_to_i16(sine(angle) * SINE_PEAK as f64);
        index += 1;
    }
    table
}

/// Sine of `angle` in [0, 2*pi), folded onto [-pi/2, pi/2] first.
const fn sine(angle: f64) -> f64 {
    let reduced = if angle < FRAC_PI_2 {
        angle
    } else if angle < PI + FRAC_PI_2 {
        PI - angle
    } else {
        angle - TAU
    };
    taylor_sine(reduced)
}

/// x - x^3/3! + x^5/5! - ..., each term derived from the previous one.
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

/// Round half away from zero (`f64::round` is not usable in const context).
const fn round_to_i16(value: f64) -> i16 {
    let half = if value < 0.0 { -0.5 } else { 0.5 };
    (value + half) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_hits_the_cardinal_points() {
        let quarter = SINE_TABLE_LEN / 4;
        assert_eq!(SINE_TABLE[0], 0);
        assert_eq!(i32::from(SINE_TABLE[quarter]), SINE_PEAK);
        assert_eq!(SINE_TABLE[2 * quarter], 0);
        assert_eq!(i32::from(SINE_TABLE[3 * quarter]), -SINE_PEAK);
    }
}
