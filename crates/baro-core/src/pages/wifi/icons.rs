//! The marks at the end of a network's row: signal strength and a lock.

use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::ui::gfx::{Arc, Canvas, fill_rounded_rect, stroke_arc};
use crate::ui::kit::Look;
use crate::ui::styling::{COLOR_STROKE, LIGHT_GRAY};
use crate::wifi::SIGNAL_BARS_MAX;

/// Width of one signal bar and the space after it.
const BAR_WIDTH_REF_PX: u32 = 6;
const BAR_GAP_REF_PX: u32 = 4;
/// Height of the tallest bar; the others step down evenly.
const BARS_HEIGHT_REF_PX: u32 = 28;
const MIN_BAR_WIDTH_PX: u32 = 2;

/// The padlock: its body, and the shackle's radius and stroke.
const LOCK_BODY_WIDTH_REF_PX: u32 = 20;
const LOCK_BODY_HEIGHT_REF_PX: u32 = 16;
const LOCK_SHACKLE_RADIUS_REF_PX: u32 = 8;
const LOCK_CORNER_REF_PX: u32 = 3;
/// Space between the lock and the signal bars.
const LOCK_GAP_REF_PX: u32 = 12;
/// Half a turn, from 9 o'clock over the top to 3 o'clock.
const SHACKLE_START_DECIDEGREES: i32 = 1800;
const SHACKLE_SWEEP_DECIDEGREES: i32 = 1800;

/// Room the marks of a secured network take, from the right edge of the
/// bars to the left edge of the lock.
pub fn marks_width_px(look: &Look) -> u32 {
    bars_width_px(look) + look.px(LOCK_GAP_REF_PX) + look.px(LOCK_BODY_WIDTH_REF_PX)
}

fn bar_width_px(look: &Look) -> u32 {
    look.px(BAR_WIDTH_REF_PX).max(MIN_BAR_WIDTH_PX)
}

fn bars_width_px(look: &Look) -> u32 {
    let bars = u32::from(SIGNAL_BARS_MAX);
    bars * bar_width_px(look) + (bars - 1) * look.px(BAR_GAP_REF_PX)
}

/// Draw `lit` of the signal bars and, for a secured network, a lock to
/// their left. `right_center` is the middle of the right edge of the bars.
pub fn draw_network_marks<C: Canvas>(
    canvas: &mut C,
    look: &Look,
    right_center: Point,
    lit: u8,
    secured: bool,
) {
    let bars_left = right_center.x - bars_width_px(look) as i32;
    draw_signal_bars(canvas, look, Point::new(bars_left, right_center.y), lit);
    if secured {
        let lock_right = bars_left - look.px(LOCK_GAP_REF_PX) as i32;
        draw_lock(canvas, look, Point::new(lock_right, right_center.y));
    }
}

/// Bars of rising height from `left_center`, the first `lit` drawn light.
fn draw_signal_bars<C: Canvas>(canvas: &mut C, look: &Look, left_center: Point, lit: u8) {
    let width = bar_width_px(look);
    let pitch = (width + look.px(BAR_GAP_REF_PX)) as i32;
    let full_height = look.px(BARS_HEIGHT_REF_PX);
    let bottom = left_center.y + full_height as i32 / 2;
    for bar in 0..SIGNAL_BARS_MAX {
        let height = full_height * u32::from(bar + 1) / u32::from(SIGNAL_BARS_MAX);
        let rect = Rectangle::new(
            Point::new(
                left_center.x + i32::from(bar) * pitch,
                bottom - height as i32,
            ),
            Size::new(width, height),
        );
        let color = if bar < lit { LIGHT_GRAY } else { COLOR_STROKE };
        fill_rounded_rect(canvas, rect, width / 2, color);
    }
}

/// A padlock whose right edge is centred on `right_center`.
fn draw_lock<C: Canvas>(canvas: &mut C, look: &Look, right_center: Point) {
    let width = look.px(LOCK_BODY_WIDTH_REF_PX);
    let body_height = look.px(LOCK_BODY_HEIGHT_REF_PX);
    let radius = look.px(LOCK_SHACKLE_RADIUS_REF_PX);
    let stroke = look.icon_stroke();
    // Body sits in the lower part of the icon, the shackle above it.
    let total_height = body_height + radius;
    let top = right_center.y - total_height as i32 / 2;
    let body = Rectangle::new(
        Point::new(right_center.x - width as i32, top + radius as i32),
        Size::new(width, body_height),
    );
    let shackle = Arc {
        center: Point::new(body.center().x, body.top_left.y),
        outer_radius_px: radius,
        thickness_px: stroke,
        start_decidegrees: SHACKLE_START_DECIDEGREES,
        sweep_decidegrees: SHACKLE_SWEEP_DECIDEGREES,
    };
    stroke_arc(canvas, &shackle, LIGHT_GRAY);
    fill_rounded_rect(canvas, body, look.px(LOCK_CORNER_REF_PX), LIGHT_GRAY);
}
