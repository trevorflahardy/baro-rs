//! A complication: one reading inside a small ring gauge.
//!
//! The ring is open at the bottom, and the label sits in the opening, so a
//! complication is a full circle of information with nothing outside it.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;

use super::gauge::{GAUGE_START_DECIDEGREES, GAUGE_SWEEP_DECIDEGREES};
use crate::ui::gfx::{Arc, CENTERED, Canvas, dim, stroke_arc};
use crate::ui::kit::Look;
use crate::ui::styling::colors::{GRAY, STATUS_TINT_ALPHA};
use crate::ui::styling::{COLOR_STROKE, LIGHT_GRAY, WHITE};

/// Clear space between the ring and the edge of the complication's slot.
const RING_INSET_REF_PX: u32 = 5;
const RING_STROKE_REF_PX: u32 = 9;
const RING_MIN_STROKE_PX: u32 = 3;

// Vertical positions of the text, as a percentage of the slot radius below
// its centre.
const VALUE_OFFSET_PERCENT: i32 = -16;
const DETAIL_OFFSET_PERCENT: i32 = 27;
const LABEL_OFFSET_PERCENT: i32 = 78;
const PERCENT: i32 = 100;

/// What a complication shows.
pub(super) struct Complication<'a> {
    pub(super) center: Point,
    /// Radius of the slot the complication fills.
    pub(super) radius_px: u32,
    /// The reading, in the middle.
    pub(super) value: &'a str,
    /// Small text under the reading: its unit.
    pub(super) detail: &'a str,
    /// Name in the ring's opening.
    pub(super) label: &'a str,
    /// Colour and filled sweep of the ring; `None` draws the complication
    /// inactive, in greys, with an empty track.
    pub(super) gauge: Option<(Rgb565, i32)>,
}

impl Complication<'_> {
    /// A point `percent` of the radius below the centre.
    pub(super) fn offset(&self, percent: i32) -> Point {
        Point::new(
            self.center.x,
            self.center.y + self.radius_px as i32 * percent / PERCENT,
        )
    }

    /// Where the reading is centred, for callers that draw their own.
    pub(super) fn value_center(&self) -> Point {
        self.offset(VALUE_OFFSET_PERCENT)
    }

    /// Where the small text under the reading is centred.
    pub(super) fn detail_center(&self) -> Point {
        self.offset(DETAIL_OFFSET_PERCENT)
    }

    fn ring(&self, look: &Look, sweep_decidegrees: i32) -> Arc {
        Arc {
            center: self.center,
            outer_radius_px: self.radius_px.saturating_sub(look.px(RING_INSET_REF_PX)),
            thickness_px: look.px(RING_STROKE_REF_PX).max(RING_MIN_STROKE_PX),
            start_decidegrees: GAUGE_START_DECIDEGREES,
            sweep_decidegrees,
        }
    }

    pub(super) fn draw<C: Canvas>(&self, canvas: &mut C, look: &Look) {
        let track = self.ring(look, GAUGE_SWEEP_DECIDEGREES);
        let (value_color, text_color) = match self.gauge {
            Some((accent, sweep)) => {
                stroke_arc(canvas, &track, dim(accent, STATUS_TINT_ALPHA));
                stroke_arc(canvas, &self.ring(look, sweep), accent);
                (WHITE, LIGHT_GRAY)
            }
            None => {
                stroke_arc(canvas, &track, COLOR_STROKE);
                (GRAY, GRAY)
            }
        };

        let type_scale = look.type_scale;
        type_scale.gauge.draw(
            canvas,
            self.value,
            self.value_center(),
            CENTERED,
            value_color,
        );
        type_scale.caption.draw(
            canvas,
            self.detail,
            self.detail_center(),
            CENTERED,
            text_color,
        );
        type_scale.caption.draw(
            canvas,
            self.label,
            self.offset(LABEL_OFFSET_PERCENT),
            CENTERED,
            text_color,
        );
    }
}
