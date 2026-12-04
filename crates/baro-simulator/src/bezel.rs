//! Masks the pixels a round panel physically cannot show.
//!
//! Pages draw into the full pixel rectangle, exactly like the framebuffer on
//! the device. Before the image reaches the window (or a screenshot) every
//! pixel outside the visible circle is painted with a hatched bezel pattern,
//! so anything a page draws there is obviously lost.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics_simulator::SimulatorDisplay;

use baro_core::display_profile::DisplayProfile;

/// Width of one diagonal stripe of the bezel hatch, in pixels.
const HATCH_STRIPE_PX: i32 = 4;

/// The two alternating bezel colors: a dull purple no page uses.
const BEZEL_DARK: Rgb565 = Rgb565::new(6, 0, 8);
const BEZEL_LIGHT: Rgb565 = Rgb565::new(12, 4, 14);

fn bezel_color(point: Point) -> Rgb565 {
    if ((point.x + point.y) / HATCH_STRIPE_PX) % 2 == 0 {
        BEZEL_DARK
    } else {
        BEZEL_LIGHT
    }
}

/// Paint every pixel `profile` cannot show with the bezel pattern.
pub fn apply_bezel_mask(display: &mut SimulatorDisplay<Rgb565>, profile: &DisplayProfile) {
    if !profile.is_round() {
        return;
    }
    let hidden = profile
        .bounds()
        .points()
        .filter(|point| !profile.is_visible(*point))
        .map(|point| Pixel(point, bezel_color(point)));
    // Drawing into a SimulatorDisplay cannot fail.
    let _ = display.draw_iter(hidden);
}
