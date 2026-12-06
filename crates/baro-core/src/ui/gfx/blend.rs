//! Alpha blending of RGB565 colours.
//!
//! Coverage and opacity are 8-bit (`0` transparent, [`OPAQUE`] solid). All
//! arithmetic is integer so blending is cheap on the ESP32-S3.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;

/// Alpha of a fully covered pixel.
pub const OPAQUE: u8 = u8::MAX;

/// Fixed-point one for blend weights (`OPAQUE` maps onto it exactly).
const WEIGHT_ONE: u32 = 256;
const WEIGHT_SHIFT: u32 = 8;
/// Bit of an 8-bit alpha that, added back in, stretches 0..=255 to 0..=256.
const ALPHA_TOP_BIT_SHIFT: u32 = 7;
const ROUNDING: u32 = WEIGHT_ONE / 2;

/// Stretch an 8-bit alpha to a `0..=WEIGHT_ONE` weight so that [`OPAQUE`]
/// reproduces the foreground exactly.
const fn weight(alpha: u8) -> u32 {
    alpha as u32 + (alpha as u32 >> ALPHA_TOP_BIT_SHIFT)
}

const fn blend_channel(background: u8, foreground: u8, weight: u32) -> u8 {
    ((foreground as u32 * weight + background as u32 * (WEIGHT_ONE - weight) + ROUNDING)
        >> WEIGHT_SHIFT) as u8
}

/// `foreground` over `background` at `alpha`.
pub fn blend(background: Rgb565, foreground: Rgb565, alpha: u8) -> Rgb565 {
    match alpha {
        0 => background,
        OPAQUE => foreground,
        _ => {
            let weight = weight(alpha);
            Rgb565::new(
                blend_channel(background.r(), foreground.r(), weight),
                blend_channel(background.g(), foreground.g(), weight),
                blend_channel(background.b(), foreground.b(), weight),
            )
        }
    }
}

/// `color` at `alpha` over black: a dimmed tint of the same hue.
///
/// On an AMOLED panel black is "off", so tracks and quiet surfaces are tints
/// of their accent rather than separate greys.
pub fn dim(color: Rgb565, alpha: u8) -> Rgb565 {
    blend(Rgb565::BLACK, color, alpha)
}

/// Product of two alphas, e.g. shape coverage times an overall opacity.
pub const fn scale_alpha(alpha: u8, by: u8) -> u8 {
    ((alpha as u32 * weight(by) + ROUNDING) >> WEIGHT_SHIFT) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb565 = Rgb565::new(31, 0, 0);
    const WHITE: Rgb565 = Rgb565::new(31, 63, 31);

    #[test]
    fn extremes_are_exact() {
        assert_eq!(blend(RED, WHITE, 0), RED);
        assert_eq!(blend(RED, WHITE, OPAQUE), WHITE);
    }

    #[test]
    fn half_alpha_lands_midway() {
        let mid = blend(Rgb565::BLACK, WHITE, 128);
        assert!((15..=16).contains(&mid.r()));
        assert!((31..=32).contains(&mid.g()));
        assert!((15..=16).contains(&mid.b()));
    }

    #[test]
    fn blending_is_monotonic_in_alpha() {
        let mut previous = 0;
        for alpha in 0..=OPAQUE {
            let green = blend(Rgb565::BLACK, WHITE, alpha).g();
            assert!(green >= previous);
            previous = green;
        }
        assert_eq!(previous, 63);
    }

    #[test]
    fn blending_a_colour_with_itself_changes_nothing() {
        for alpha in [1, 77, 128, 254] {
            assert_eq!(blend(WHITE, WHITE, alpha), WHITE);
            assert_eq!(blend(RED, RED, alpha), RED);
        }
    }

    #[test]
    fn scaled_alpha_keeps_identities() {
        assert_eq!(scale_alpha(200, OPAQUE), 200);
        assert_eq!(scale_alpha(200, 0), 0);
        assert_eq!(scale_alpha(OPAQUE, 128), 128);
    }
}
