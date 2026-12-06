//! Wi-Fi status page.
//!
//! A full-screen notice shown while the device joins a network at boot, and
//! when it could not: a Wi-Fi glyph, a headline and one line of detail.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::display_profile::DisplayProfile;
use crate::pages::page::Page;
use crate::ui::core::{Action, PageId, TouchEvent};
use crate::ui::gfx::{Arc, CENTERED, Canvas, fill_circle, stroke_arc, stroke_line};
use crate::ui::kit::Look;
use crate::ui::styling::{
    COLOR_BACKGROUND, COLOR_BAD_FOREGROUND, COLOR_EXCELLENT_FOREGROUND, COLOR_STROKE, LIGHT_GRAY,
    WHITE,
};

/// Where the glyph's arcs converge, below the top of the reference panel.
const GLYPH_BASE_REF_PX: u32 = 226;
/// Spacing between the glyph's arcs, and the radius of the innermost one.
const GLYPH_STEP_REF_PX: u32 = 34;
/// Stroke of the glyph's arcs.
const GLYPH_STROKE_REF_PX: u32 = 14;
const GLYPH_MIN_STROKE_PX: u32 = 3;
/// Arcs fanning out above the dot.
const GLYPH_ARC_COUNT: u32 = 3;
/// The arcs open upward: a quarter turn centred on 12 o'clock.
const GLYPH_START_DECIDEGREES: i32 = 2250;
const GLYPH_SWEEP_DECIDEGREES: i32 = 900;
/// Arcs drawn in the accent while connecting; the rest stay dim, as if the
/// signal were still building.
const CONNECTING_LIT_ARCS: u32 = 1;

const HEADLINE_REF_PX: u32 = 290;
const DETAIL_REF_PX: u32 = 336;

/// What the page reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiState {
    /// Joining the network.
    Connecting,
    /// No connection could be made.
    Error,
}

impl WifiState {
    const fn headline(self) -> &'static str {
        match self {
            Self::Connecting => "Connecting to Wi-Fi",
            Self::Error => "No Wi-Fi connection",
        }
    }

    const fn detail(self) -> &'static str {
        match self {
            Self::Connecting => "Please wait...",
            Self::Error => "Data cannot be updated.",
        }
    }
}

/// Full-screen Wi-Fi notice.
pub struct WifiStatusPage {
    look: Look,
    state: WifiState,
    dirty: bool,
}

impl WifiStatusPage {
    /// Create the page in the given state for the panel `profile` describes.
    pub fn new(profile: DisplayProfile, state: WifiState) -> Self {
        Self {
            look: Look::new(profile),
            state,
            dirty: true,
        }
    }

    /// Update the displayed state, marking the page dirty if it changed.
    pub fn set_state(&mut self, state: WifiState) {
        if self.state != state {
            self.state = state;
            self.dirty = true;
        }
    }

    pub fn state(&self) -> WifiState {
        self.state
    }

    fn point_at(&self, reference_y_px: u32) -> Point {
        Point::new(
            self.look.profile.center().x,
            self.look.px(reference_y_px) as i32,
        )
    }

    /// Colour of arc `index` (0 is innermost) and of the dot.
    fn glyph_colors(&self, index: u32) -> Rgb565 {
        match self.state {
            WifiState::Connecting if index < CONNECTING_LIT_ARCS => COLOR_EXCELLENT_FOREGROUND,
            WifiState::Connecting | WifiState::Error => COLOR_STROKE,
        }
    }

    fn draw_glyph<D: Canvas>(&self, display: &mut D) {
        let base = self.point_at(GLYPH_BASE_REF_PX);
        let step = self.look.px(GLYPH_STEP_REF_PX);
        let stroke = self.look.px(GLYPH_STROKE_REF_PX).max(GLYPH_MIN_STROKE_PX);

        for index in 0..GLYPH_ARC_COUNT {
            let arc = Arc {
                center: base,
                outer_radius_px: step * (index + 1) + stroke / 2,
                thickness_px: stroke,
                start_decidegrees: GLYPH_START_DECIDEGREES,
                sweep_decidegrees: GLYPH_SWEEP_DECIDEGREES,
            };
            stroke_arc(display, &arc, self.glyph_colors(index));
        }
        let dot_color = match self.state {
            WifiState::Connecting => COLOR_EXCELLENT_FOREGROUND,
            WifiState::Error => COLOR_STROKE,
        };
        fill_circle(display, base, stroke * 2 / 3, dot_color);

        if self.state == WifiState::Error {
            // Strike the glyph through, with a black margin so the slash
            // reads as cutting the arcs rather than lying on them.
            let reach = (step * GLYPH_ARC_COUNT) as i32;
            let from = Point::new(base.x - reach * 2 / 3, base.y - reach);
            let to = Point::new(base.x + reach * 2 / 3, base.y + stroke as i32);
            stroke_line(display, from, to, stroke * 2, COLOR_BACKGROUND);
            stroke_line(display, from, to, stroke * 2 / 3, COLOR_BAD_FOREGROUND);
        }
    }
}

impl Page for WifiStatusPage {
    fn id(&self) -> PageId {
        PageId::WifiStatus
    }

    fn title(&self) -> &str {
        match self.state {
            WifiState::Connecting => "WiFi Connecting",
            WifiState::Error => "WiFi Error",
        }
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, _event: TouchEvent) -> Option<Action> {
        None
    }

    fn update(&mut self) {}

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        self.draw_glyph(display);
        let type_scale = self.look.type_scale;
        type_scale.title.draw(
            display,
            self.state.headline(),
            self.point_at(HEADLINE_REF_PX),
            CENTERED,
            WHITE,
        );
        type_scale.caption.draw(
            display,
            self.state.detail(),
            self.point_at(DETAIL_REF_PX),
            CENTERED,
            LIGHT_GRAY,
        );
        Ok(())
    }

    fn bounds(&self) -> Rectangle {
        self.look.profile.bounds()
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framebuffer::FrameBuffer;

    #[test]
    fn changing_state_marks_the_page_dirty_once() {
        let mut page = WifiStatusPage::new(DisplayProfile::ROUND_466, WifiState::Connecting);
        page.mark_clean();
        page.set_state(WifiState::Connecting);
        assert!(!page.is_dirty());
        page.set_state(WifiState::Error);
        assert!(page.is_dirty());
        assert_eq!(page.state(), WifiState::Error);
    }

    #[test]
    fn text_fits_the_glass_at_its_row() {
        for profile in [
            DisplayProfile::ROUND_466,
            DisplayProfile::ROUND_240,
            DisplayProfile::rectangular(320, 240),
        ] {
            for state in [WifiState::Connecting, WifiState::Error] {
                let page = WifiStatusPage::new(profile, state);
                let font = page.look.type_scale.caption;
                let row = page.point_at(DETAIL_REF_PX).y;
                let band = profile.safe_band(row, font.line_height(), 0);
                assert!(
                    font.text_width(state.detail()) <= band.size.width,
                    "{profile:?}"
                );
            }
        }
    }

    #[test]
    fn states_look_different() {
        let profile = DisplayProfile::ROUND_466;
        let render = |state| {
            let mut page = WifiStatusPage::new(profile, state);
            let mut canvas = FrameBuffer::new(&profile);
            let _ = page.draw_page(&mut canvas);
            canvas.pixel(Point::new(233, GLYPH_BASE_REF_PX as i32))
        };
        assert_ne!(render(WifiState::Connecting), render(WifiState::Error));
    }
}
