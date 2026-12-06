//! Where the face puts its hub and complications on a given panel.

use embedded_graphics::prelude::*;

use crate::sensors::SensorType;
use crate::ui::gfx::trig::{TRIG_SHIFT, sin_cos};
use crate::ui::kit::Look;

/// One slot per sensor, in [`SensorType::ALL`] order, then the device slot.
pub(super) const SLOT_COUNT: usize = SensorType::ALL.len() + 1;
/// Index of the device complication.
pub(super) const SYSTEM_SLOT: usize = SLOT_COUNT - 1;

/// Clear space between the complications and the edge of the glass.
const EDGE_MARGIN_REF_PX: u32 = 4;

/// Seven equal circles packed in a circle (six around one) each have a third
/// of its radius.
const HONEYCOMB_RADIUS_DIVISOR: u32 = 3;

/// Direction of each slot from the centre of a round panel, clockwise from
/// 3 o'clock: sensors across the top and right, the device at the bottom.
const SLOT_DECIDEGREES: [i32; SLOT_COUNT] = [2100, 2700, 3300, 300, 1500, 900];

/// Complications per row on a rectangular panel.
const GRID_COLUMNS: usize = 3;
const GRID_ROWS: usize = SLOT_COUNT / GRID_COLUMNS;
/// Height of the band between the two rows that holds the verdict.
const GRID_HUB_BAND_REF_PX: u32 = 56;

/// Geometry of the face.
#[derive(Debug, Clone, Copy)]
pub(super) struct FaceLayout {
    /// Centre of each complication.
    pub(super) slots: [Point; SLOT_COUNT],
    /// Radius every complication may fill; also its touch radius.
    pub(super) slot_radius_px: u32,
    /// Centre of the verdict.
    pub(super) hub: Point,
    /// Radius of the hub's slot, or `None` where the verdict is a chip.
    pub(super) hub_radius_px: Option<u32>,
}

impl FaceLayout {
    pub(super) fn for_look(look: &Look) -> Self {
        if look.profile.is_round() {
            Self::honeycomb(look)
        } else {
            Self::grid(look)
        }
    }

    /// Six complications around the hub, all the same size, touching the
    /// edge of the glass.
    fn honeycomb(look: &Look) -> Self {
        let center = look.profile.center();
        let usable_radius =
            (look.profile.diameter_px() / 2).saturating_sub(look.px(EDGE_MARGIN_REF_PX));
        let slot_radius_px = usable_radius / HONEYCOMB_RADIUS_DIVISOR;
        let orbit = (usable_radius - slot_radius_px) as i32;

        let slots = SLOT_DECIDEGREES.map(|decidegrees| {
            let (sin, cos) = sin_cos(decidegrees);
            center + Point::new((orbit * cos) >> TRIG_SHIFT, (orbit * sin) >> TRIG_SHIFT)
        });
        Self {
            slots,
            slot_radius_px,
            hub: center,
            hub_radius_px: Some(slot_radius_px),
        }
    }

    /// Two rows of three, with the verdict in a band between them.
    fn grid(look: &Look) -> Self {
        let bounds = look.profile.bounds();
        let band = look.px(GRID_HUB_BAND_REF_PX);
        let cell_width = bounds.size.width / GRID_COLUMNS as u32;
        let row_height = bounds.size.height.saturating_sub(band) / GRID_ROWS as u32;
        let slot_radius_px = cell_width.min(row_height) / 2;

        let mut slots = [Point::zero(); SLOT_COUNT];
        for (index, slot) in slots.iter_mut().enumerate() {
            let column = (index % GRID_COLUMNS) as u32;
            let x = cell_width * column + cell_width / 2;
            let y = if index < GRID_COLUMNS {
                row_height / 2
            } else {
                bounds.size.height - row_height / 2
            };
            *slot = bounds.top_left + Point::new(x as i32, y as i32);
        }
        Self {
            slots,
            slot_radius_px,
            hub: look.profile.center(),
            hub_radius_px: None,
        }
    }

    /// The slot whose circle contains `point`.
    pub(super) fn slot_at(&self, point: Point) -> Option<usize> {
        self.slots
            .iter()
            .position(|center| within(*center, self.slot_radius_px, point))
    }

    pub(super) fn hub_contains(&self, point: Point) -> bool {
        self.hub_radius_px
            .is_some_and(|radius| within(self.hub, radius, point))
    }
}

fn within(center: Point, radius_px: u32, point: Point) -> bool {
    let delta = point - center;
    let distance_squared = delta.x * delta.x + delta.y * delta.y;
    distance_squared <= (radius_px * radius_px) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display_profile::DisplayProfile;
    use crate::ui::kit::TOUCH_TARGET_REF_PX;

    fn layout(profile: DisplayProfile) -> FaceLayout {
        FaceLayout::for_look(&Look::new(profile))
    }

    #[test]
    fn complications_stay_inside_the_glass_without_overlapping() {
        for profile in [
            DisplayProfile::ROUND_466,
            DisplayProfile::ROUND_240,
            DisplayProfile::rectangular(320, 240),
        ] {
            let layout = layout(profile);
            let diameter = (layout.slot_radius_px * 2) as i32;
            for (index, center) in layout.slots.iter().enumerate() {
                // The four points of the circle furthest along each axis.
                let radius = layout.slot_radius_px as i32 - 1;
                for offset in [
                    Point::new(radius, 0),
                    Point::new(-radius, 0),
                    Point::new(0, radius),
                    Point::new(0, -radius),
                ] {
                    assert!(
                        profile.is_visible(*center + offset),
                        "{profile:?} slot {index}"
                    );
                }
                for other in &layout.slots[index + 1..] {
                    let delta = *other - *center;
                    let distance_squared = delta.x * delta.x + delta.y * delta.y;
                    // Neighbours may touch; rounding may cost a pixel.
                    assert!(
                        distance_squared >= (diameter - 2) * (diameter - 2),
                        "{profile:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_target_is_a_full_touch_target_on_the_reference_panel() {
        let look = Look::new(DisplayProfile::ROUND_466);
        let layout = FaceLayout::for_look(&look);
        let minimum = look.px(TOUCH_TARGET_REF_PX);
        assert!(layout.slot_radius_px * 2 >= minimum);
        assert!(layout.hub_radius_px.expect("round panels have a hub disc") * 2 >= minimum);
    }

    #[test]
    fn a_point_belongs_to_at_most_one_target() {
        let layout = layout(DisplayProfile::ROUND_466);
        for (index, center) in layout.slots.iter().enumerate() {
            assert_eq!(layout.slot_at(*center), Some(index));
            assert!(!layout.hub_contains(*center));
        }
        assert_eq!(layout.slot_at(layout.hub), None);
        assert!(layout.hub_contains(layout.hub));
    }
}
