//! An on-screen keyboard for printable ASCII: its layers and the grid its
//! keys are laid out on.
//!
//! # Why the keys are smaller than a touch target
//!
//! Elsewhere every touch target is at least 9 mm (`TOUCH_TARGET_REF_PX`,
//! 116 px on the 466 px panel). A keyboard cannot be: below the line it
//! writes on, the round glass has room for about seven keys of that size, so
//! printable ASCII would take over a dozen pages, or two taps a character.
//!
//! Instead the characters are split into four layers of at most
//! [`LAYER_MAX_CHARS`] (lower case, upper case, digits with common symbols,
//! other symbols), as on a phone, and [`KeyGrid::fit`] makes the keys as
//! large as the glass allows for one layer plus the four control keys. Rows
//! are laid out with `DisplayProfile::safe_band`, so each row holds as many
//! keys as the glass is wide there. A touch anywhere in a key's cell (the
//! key and half the gap around it) presses it, so the target is the key
//! pitch rather than the drawn key.

extern crate alloc;
use alloc::vec::Vec;

use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::display_profile::DisplayProfile;

/// Most characters on one layer.
pub const LAYER_MAX_CHARS: usize = 26;

/// Keys that are on every layer, in the order they fill the last slots.
pub const CONTROL_KEYS: [Key; 4] = [Key::Shift, Key::Switch, Key::Backspace, Key::Join];

/// Slots a keyboard grid needs: the fullest layer and the controls.
pub const KEY_SLOTS: usize = LAYER_MAX_CHARS + CONTROL_KEYS.len();

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// Digits with the symbols a phone keeps beside them, and the space.
const DIGITS: &str = "1234567890-/:;()$&@\".,?!' ";
/// The rest of printable ASCII.
const SYMBOLS: &str = "[]{}#%^*+=_\\|~<>`";

/// One page of characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyLayer {
    Lower,
    Upper,
    Digits,
    Symbols,
}

impl KeyLayer {
    pub const ALL: [Self; 4] = [Self::Lower, Self::Upper, Self::Digits, Self::Symbols];

    /// The characters on this layer, in key order.
    pub const fn chars(self) -> &'static str {
        match self {
            Self::Lower => LOWER,
            Self::Upper => UPPER,
            Self::Digits => DIGITS,
            Self::Symbols => SYMBOLS,
        }
    }

    /// The layer the shift key leads to: the other case, or the other
    /// symbols.
    pub const fn shifted(self) -> Self {
        match self {
            Self::Lower => Self::Upper,
            Self::Upper => Self::Lower,
            Self::Digits => Self::Symbols,
            Self::Symbols => Self::Digits,
        }
    }

    /// The layer the switch key leads to: symbols from letters, letters
    /// from symbols.
    pub const fn switched(self) -> Self {
        match self {
            Self::Lower | Self::Upper => Self::Digits,
            Self::Digits | Self::Symbols => Self::Lower,
        }
    }

    /// What the shift key says on this layer: the layer it leads to.
    pub const fn shift_label(self) -> &'static str {
        match self {
            Self::Lower => "ABC",
            Self::Upper => "abc",
            Self::Digits => "#+=",
            Self::Symbols => "123",
        }
    }

    /// What the switch key says on this layer.
    pub const fn switch_label(self) -> &'static str {
        match self {
            Self::Lower | Self::Upper => "123",
            Self::Digits | Self::Symbols => "abc",
        }
    }
}

/// One key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    /// Other case, or other symbols.
    Shift,
    /// Letters to symbols and back.
    Switch,
    Backspace,
    /// Join the network with what was typed.
    Join,
}

/// The key in `slot` of a grid of `slot_count` slots on `layer`: the
/// layer's characters fill the first slots, the controls the last ones, and
/// any slots between are empty.
pub fn key_in_slot(layer: KeyLayer, slot: usize, slot_count: usize) -> Option<Key> {
    let controls_from = slot_count.checked_sub(CONTROL_KEYS.len())?;
    if slot >= controls_from {
        return CONTROL_KEYS.get(slot - controls_from).copied();
    }
    layer.chars().chars().nth(slot).map(Key::Char)
}

/// Where the keys are: equal square keys in rows, each row as wide as the
/// glass allows at its height and centred on the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyGrid {
    slots: Vec<Rectangle>,
    key_px: u32,
    gap_px: u32,
}

impl KeyGrid {
    /// The grid with the largest keys, at most `max_key_px`, that gives
    /// `slot_count` slots inside `area` on `profile`, `gap_px` apart and
    /// `margin_px` clear of the glass's edge. Empty when not even one-pixel
    /// keys fit.
    pub fn fit(
        profile: &DisplayProfile,
        area: Rectangle,
        gap_px: u32,
        margin_px: u32,
        slot_count: usize,
        max_key_px: u32,
    ) -> Self {
        (1..=max_key_px)
            .rev()
            .find_map(|key_px| {
                let rows = row_capacities(profile, area, key_px, gap_px, margin_px);
                let total: usize = rows.iter().map(|row| row.1).sum();
                (total >= slot_count)
                    .then(|| Self::build(profile, rows, slot_count, key_px, gap_px))
            })
            .unwrap_or(Self {
                slots: Vec::new(),
                key_px: 0,
                gap_px,
            })
    }

    fn build(
        profile: &DisplayProfile,
        mut rows: Vec<(i32, usize)>,
        slot_count: usize,
        key_px: u32,
        gap_px: u32,
    ) -> Self {
        trim_to(&mut rows, slot_count);
        let pitch = (key_px + gap_px) as i32;
        let center_x = profile.center().x;
        let mut slots = Vec::with_capacity(slot_count);
        for (top, count) in rows {
            let row_width = count as i32 * pitch - gap_px as i32;
            let left = center_x - row_width / 2;
            for column in 0..count as i32 {
                let corner = Point::new(left + column * pitch, top);
                slots.push(Rectangle::new(corner, Size::new(key_px, key_px)));
            }
        }
        Self {
            slots,
            key_px,
            gap_px,
        }
    }

    /// Side of every key.
    pub fn key_px(&self) -> u32 {
        self.key_px
    }

    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// Where the key of `slot` is drawn.
    pub fn slot(&self, slot: usize) -> Option<Rectangle> {
        self.slots.get(slot).copied()
    }

    /// The slot whose cell (its key and half the gap around it) holds
    /// `point`.
    pub fn slot_at(&self, point: Point) -> Option<usize> {
        let half_gap = (self.gap_px / 2) as i32;
        self.slots.iter().position(|slot| {
            let cell = Rectangle::new(
                slot.top_left - Point::new(half_gap, half_gap),
                slot.size + Size::new(self.gap_px, self.gap_px),
            );
            cell.contains(point)
        })
    }
}

/// Top and number of keys of each row that fits in `area` with keys of
/// `key_px`.
fn row_capacities(
    profile: &DisplayProfile,
    area: Rectangle,
    key_px: u32,
    gap_px: u32,
    margin_px: u32,
) -> Vec<(i32, usize)> {
    let pitch = key_px + gap_px;
    let area_bottom = area.top_left.y + area.size.height as i32;
    let mut rows = Vec::new();
    let mut top = area.top_left.y;
    while top + key_px as i32 <= area_bottom {
        let band = profile.safe_band(top, key_px, margin_px);
        let width = band.size.width.min(area.size.width);
        let count = ((width + gap_px) / pitch) as usize;
        if count > 0 {
            rows.push((top, count));
        }
        top += pitch as i32;
    }
    rows
}

/// Take keys off the fullest rows until there are `slot_count`, so the
/// spare room is spread instead of left as a half-empty last row.
fn trim_to(rows: &mut Vec<(i32, usize)>, slot_count: usize) {
    let mut total: usize = rows.iter().map(|row| row.1).sum();
    while total > slot_count {
        let Some(fullest) = rows.iter_mut().max_by_key(|row| row.1) else {
            break;
        };
        fullest.1 -= 1;
        total -= 1;
    }
    rows.retain(|row| row.1 > 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUND: DisplayProfile = DisplayProfile::ROUND_466;

    fn round_grid() -> KeyGrid {
        let area = Rectangle::new(Point::new(0, 118), Size::new(466, 326));
        KeyGrid::fit(&ROUND, area, 4, 8, KEY_SLOTS, 116)
    }

    #[test]
    fn the_layers_hold_every_printable_ascii_character_once() {
        let mut all: Vec<char> = KeyLayer::ALL
            .iter()
            .flat_map(|layer| layer.chars().chars())
            .collect();
        all.sort_unstable();
        let printable: Vec<char> = (' '..='~').collect();
        assert_eq!(all, printable);
        for layer in KeyLayer::ALL {
            assert!(layer.chars().chars().count() <= LAYER_MAX_CHARS);
        }
    }

    #[test]
    fn shift_and_switch_reach_every_layer_and_come_back() {
        for layer in KeyLayer::ALL {
            assert_eq!(layer.shifted().shifted(), layer);
            assert_ne!(layer.switched(), layer);
        }
        assert_eq!(KeyLayer::Lower.switched().shifted(), KeyLayer::Symbols);
    }

    #[test]
    fn characters_fill_the_first_slots_and_controls_the_last() {
        let slots = KEY_SLOTS + 2;
        assert_eq!(key_in_slot(KeyLayer::Lower, 0, slots), Some(Key::Char('a')));
        assert_eq!(
            key_in_slot(KeyLayer::Lower, 25, slots),
            Some(Key::Char('z'))
        );
        assert_eq!(key_in_slot(KeyLayer::Lower, 26, slots), None);
        assert_eq!(
            key_in_slot(KeyLayer::Lower, slots - 4, slots),
            Some(Key::Shift)
        );
        assert_eq!(
            key_in_slot(KeyLayer::Lower, slots - 1, slots),
            Some(Key::Join)
        );
        assert_eq!(key_in_slot(KeyLayer::Lower, slots, slots), None);
        assert_eq!(key_in_slot(KeyLayer::Symbols, 17, slots), None);
    }

    #[test]
    fn the_grid_has_exactly_the_slots_asked_for_inside_the_glass() {
        let grid = round_grid();
        assert_eq!(grid.slot_count(), KEY_SLOTS);
        for slot in 0..grid.slot_count() {
            let key = grid.slot(slot).expect("slot exists");
            let corner = key.bottom_right().expect("key is not empty");
            assert!(ROUND.is_visible(key.top_left));
            assert!(ROUND.is_visible(corner));
            assert!(ROUND.is_visible(Point::new(corner.x, key.top_left.y)));
            assert!(ROUND.is_visible(Point::new(key.top_left.x, corner.y)));
        }
    }

    #[test]
    fn keys_do_not_overlap() {
        let grid = round_grid();
        for a in 0..grid.slot_count() {
            for b in a + 1..grid.slot_count() {
                let overlap = grid.slot(a).unwrap().intersection(&grid.slot(b).unwrap());
                assert!(overlap.is_zero_sized(), "{a} and {b}");
            }
        }
    }

    #[test]
    fn larger_keys_would_not_fit() {
        let grid = round_grid();
        let area = Rectangle::new(Point::new(0, 118), Size::new(466, 326));
        let total: usize = row_capacities(&ROUND, area, grid.key_px() + 1, 4, 8)
            .iter()
            .map(|row| row.1)
            .sum();
        assert!(total < KEY_SLOTS);
    }

    #[test]
    fn a_touch_anywhere_in_a_cell_presses_its_key() {
        let grid = round_grid();
        for slot in 0..grid.slot_count() {
            let key = grid.slot(slot).unwrap();
            assert_eq!(grid.slot_at(key.center()), Some(slot));
            assert_eq!(grid.slot_at(key.top_left - Point::new(1, 1)), Some(slot));
            let corner = key.bottom_right().unwrap();
            assert_eq!(grid.slot_at(corner + Point::new(1, 1)), Some(slot));
        }
        assert_eq!(grid.slot_at(Point::new(233, 5)), None);
    }

    #[test]
    fn rows_are_centred_on_the_panel() {
        let grid = round_grid();
        let first = grid.slot(0).unwrap();
        let mut row_end = first;
        for slot in 1..grid.slot_count() {
            let key = grid.slot(slot).unwrap();
            if key.top_left.y != first.top_left.y {
                break;
            }
            row_end = key;
        }
        let left = first.top_left.x;
        let right = row_end.top_left.x + row_end.size.width as i32;
        assert!(((left + right) / 2 - ROUND.center().x).abs() <= 1);
    }

    #[test]
    fn nothing_fits_in_an_empty_area() {
        let area = Rectangle::new(Point::new(0, 0), Size::new(0, 0));
        assert_eq!(KeyGrid::fit(&ROUND, area, 4, 8, 4, 116).slot_count(), 0);
    }
}
