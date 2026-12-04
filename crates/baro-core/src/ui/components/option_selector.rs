// src/ui/components/option_selector.rs
//! Generic radio-button style selector for choosing one of N options.
//!
//! Displays a titled section with option cards, each showing a radio button,
//! label, and subtitle. Exactly one option is selected at a time.
//!
//! An option is chosen when the finger lifts, not when it lands, and only if
//! the finger stayed put: a press that turns into a drag is a scroll, so the
//! cards can be dragged to scroll the page they sit on.
//!
//! On round panels ([`OptionSelector::with_round_frame`]) the cards follow
//! the chord at their height, and title and text are centred.
//!
//! # Usage
//! ```ignore
//! let mut selector = OptionSelector::<2>::new(Point::new(8, 20), 304, "Temperature Unit", 0);
//! selector.add_option("Celsius", "Metric (°C)");
//! selector.add_option("Fahrenheit", "Imperial (°F)");
//!
//! // In touch handler — returns Some(index) on the release that changes it:
//! if let Some(new_index) = selector.handle_touch(event) {
//!     // Map index to your enum/action
//! }
//! ```

use embedded_graphics::Drawable as EgDrawable;
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::iso_8859_1::FONT_6X10;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{
    Circle, PrimitiveStyle, PrimitiveStyleBuilder, Rectangle, RoundedRectangle,
};
use embedded_graphics::text::{Alignment, Text};
use heapless::Vec;

use crate::ui::Drawable;
use crate::ui::core::{DirtyRegion, TouchEvent};
use crate::ui::round::RoundFrame;
use crate::ui::styling::{COLOR_FOREGROUND, WHITE};

// ---------------------------------------------------------------------------
// Layout constants
// ---------------------------------------------------------------------------

/// Height of each option card in pixels
const OPTION_CARD_HEIGHT_PX: u32 = 36;

/// Vertical gap between option cards
const OPTION_CARD_GAP_PX: u32 = 2;

/// Corner radius for option card pills
const PILL_CORNER_RADIUS: u32 = 6;

/// Radio button outer diameter
const RADIO_OUTER_DIAMETER: u32 = 12;

/// Radio button inner diameter (filled when selected)
const RADIO_INNER_DIAMETER: u32 = 6;

/// Height of the section title above the cards
const TITLE_HEIGHT_PX: u32 = 14;

/// Horizontal inset for the title text from the selector origin
const TITLE_INSET_X: i32 = 4;

/// Baseline of the title below the selector origin
const TITLE_BASELINE_PX: i32 = 10;

/// Gap between the card's left edge and the radio button centre
const RADIO_INSET_X: i32 = 16;

/// Gap between the radio button and the label
const LABEL_GAP_X: i32 = 10;

/// Baseline of the label below the card top
const LABEL_BASELINE_PX: i32 = 14;

/// Baseline distance from the label to the subtitle
const SUBTITLE_OFFSET_PX: i32 = 12;

/// Gap below a round section title, before the first card
const ROUND_TITLE_GAP_PX: u32 = 6;

/// Movement after a press beyond which the touch is a scroll, not a tap
const TAP_SLOP_PX: u32 = 8;

// ---------------------------------------------------------------------------
// Colors
// ---------------------------------------------------------------------------

/// Accent color for the selected option card background
const COLOR_ACCENT: Rgb565 = Rgb565::new(8, 40, 12);

/// Darkened accent for pressed-and-selected feedback
const COLOR_ACCENT_PRESSED: Rgb565 = Rgb565::new(6, 32, 9);

/// Highlight for pressed-but-unselected feedback
const COLOR_PRESSED: Rgb565 = Rgb565::new(4, 12, 5);

/// Muted text for subtitles on unselected cards
const COLOR_MUTED_TEXT: Rgb565 = Rgb565::new(18, 36, 18);

/// Muted text for subtitles on selected (accent) cards
const COLOR_SELECTED_SUBTITLE: Rgb565 = Rgb565::new(20, 40, 20);

/// Subtitle on selected cards of round panels: dark on the accent, because
/// the centred subtitle is the only text left on the card besides the label
const COLOR_ROUND_SELECTED_SUBTITLE: Rgb565 = Rgb565::new(2, 14, 4);

// ---------------------------------------------------------------------------
// SelectOption
// ---------------------------------------------------------------------------

/// A single option with a label and subtitle.
pub struct SelectOption {
    label: heapless::String<24>,
    subtitle: heapless::String<32>,
}

// ---------------------------------------------------------------------------
// OptionSelector
// ---------------------------------------------------------------------------

/// Generic radio-button style selector for choosing one of N options.
///
/// The component is positioned via [`set_origin`](Self::set_origin) and
/// sized by the `width` given at construction. Height is determined
/// automatically from the number of options added via
/// [`add_option`](Self::add_option).
///
/// # Type Parameters
/// - `N`: Maximum number of options (const generic).
pub struct OptionSelector<const N: usize> {
    origin: Point,
    width: u32,
    title: heapless::String<24>,
    options: Vec<SelectOption, N>,
    selected: usize,
    pressed: Option<usize>,
    /// Where the current press landed, to tell a tap from a drag.
    press_point: Option<Point>,
    /// Set on round panels: chord-following cards and centred text.
    round: Option<RoundFrame>,
    dirty: bool,
}

impl<const N: usize> OptionSelector<N> {
    /// Create a new option selector.
    ///
    /// # Parameters
    /// - `origin`: Top-left position in screen space (title starts here).
    /// - `width`: Width of the option cards.
    /// - `title`: Section title displayed above the option cards.
    /// - `selected`: Index of the initially selected option.
    pub fn new(origin: Point, width: u32, title: &str, selected: usize) -> Self {
        let mut title_str = heapless::String::new();
        title_str.push_str(title).ok();

        Self {
            origin,
            width,
            title: title_str,
            options: Vec::new(),
            selected,
            pressed: None,
            press_point: None,
            round: None,
            dirty: true,
        }
    }

    /// Lay the selector out for a round panel.
    pub fn with_round_frame(mut self, frame: RoundFrame) -> Self {
        self.round = Some(frame);
        self
    }

    /// Add an option with a label and subtitle.
    ///
    /// Options are displayed in the order they are added.
    /// Returns `&mut Self` for chaining.
    pub fn add_option(&mut self, label: &str, subtitle: &str) -> &mut Self {
        let mut label_str = heapless::String::new();
        label_str.push_str(label).ok();
        let mut subtitle_str = heapless::String::new();
        subtitle_str.push_str(subtitle).ok();

        self.options
            .push(SelectOption {
                label: label_str,
                subtitle: subtitle_str,
            })
            .ok();

        self
    }

    /// Get the currently selected index.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Set the selected index programmatically. Marks dirty if changed.
    pub fn set_selected(&mut self, index: usize) {
        if self.selected != index && index < self.options.len() {
            self.selected = index;
            self.dirty = true;
        }
    }

    /// Update the screen-space origin (e.g. after scroll offset changes).
    pub fn set_origin(&mut self, origin: Point) {
        if self.origin != origin {
            self.origin = origin;
            self.dirty = true;
        }
    }

    /// Total height of this selector (title + all option cards + gaps).
    pub fn total_height(&self) -> u32 {
        let n = self.options.len() as u32;
        if n == 0 {
            return self.title_height();
        }
        self.title_height() + n * self.card_height() + (n - 1) * OPTION_CARD_GAP_PX
    }

    fn title_height(&self) -> u32 {
        match self.round {
            Some(frame) => frame.caption_font().character_size.height + ROUND_TITLE_GAP_PX,
            None => TITLE_HEIGHT_PX,
        }
    }

    fn card_height(&self) -> u32 {
        self.round
            .map_or(OPTION_CARD_HEIGHT_PX, |frame| frame.two_line_row_height())
    }

    /// Handle a touch event.
    ///
    /// Returns `Some(index)` on the release that **changed** the selection (a
    /// tap on a previously unselected option). Returns `None` otherwise.
    ///
    /// Even when `None` is returned, the internal `pressed` state may have
    /// changed — check [`is_dirty`](Drawable::is_dirty) to decide whether a
    /// redraw is needed.
    pub fn handle_touch(&mut self, event: TouchEvent) -> Option<usize> {
        match event {
            TouchEvent::Press(point) => {
                let pt = point.to_point();
                self.press_point = Some(pt);
                // Remember the press without redrawing: the display manager
                // treats a press that changes the page as a completed tap and
                // drops that gesture's release, which completes the choice.
                self.pressed =
                    (0..self.options.len()).find(|&i| self.option_bounds(i).contains(pt));
                None
            }
            TouchEvent::Drag(point) => {
                if self.moved_beyond_tap_slop(point.to_point()) {
                    // The user is scrolling, not choosing.
                    self.set_pressed(None);
                }
                None
            }
            TouchEvent::Release(_) => {
                let tapped = self.pressed;
                self.set_pressed(None);
                self.press_point = None;
                match tapped {
                    Some(i) if i != self.selected => {
                        self.selected = i;
                        Some(i)
                    }
                    _ => None,
                }
            }
        }
    }

    fn set_pressed(&mut self, pressed: Option<usize>) {
        if self.pressed != pressed {
            self.pressed = pressed;
            self.dirty = true;
        }
    }

    fn moved_beyond_tap_slop(&self, point: Point) -> bool {
        self.press_point.is_none_or(|start| {
            let delta = point - start;
            delta.x.unsigned_abs() > TAP_SLOP_PX || delta.y.unsigned_abs() > TAP_SLOP_PX
        })
    }

    // -----------------------------------------------------------------------
    // Layout helpers
    // -----------------------------------------------------------------------

    /// Screen-space bounds of the option card at `index`.
    fn option_bounds(&self, index: usize) -> Rectangle {
        let card_height = self.card_height();
        let cards_y = self.origin.y + self.title_height() as i32;
        let y = cards_y + (index as u32 * (card_height + OPTION_CARD_GAP_PX)) as i32;
        match self.round {
            Some(frame) => frame.row(y, card_height),
            None => Rectangle::new(
                Point::new(self.origin.x, y),
                Size::new(self.width, card_height),
            ),
        }
    }

    // -----------------------------------------------------------------------
    // Drawing helpers
    // -----------------------------------------------------------------------

    fn draw_option_card<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        card_bounds: Rectangle,
        is_selected: bool,
        is_pressed: bool,
        option: &SelectOption,
    ) -> Result<(), D::Error> {
        // Card background with press/selection feedback
        let bg_color = match (is_selected, is_pressed) {
            (true, true) => COLOR_ACCENT_PRESSED,
            (true, false) => COLOR_ACCENT,
            (false, true) => COLOR_PRESSED,
            (false, false) => COLOR_FOREGROUND,
        };
        let subtitle_color = if is_selected {
            COLOR_SELECTED_SUBTITLE
        } else {
            COLOR_MUTED_TEXT
        };

        RoundedRectangle::with_equal_corners(
            card_bounds,
            Size::new(PILL_CORNER_RADIUS, PILL_CORNER_RADIUS),
        )
        .into_styled(PrimitiveStyle::with_fill(bg_color))
        .draw(display)?;

        if let Some(frame) = self.round {
            // The accent fill marks the choice; centred text has no room
            // for a radio button on the narrow chords.
            let (label_center, subtitle_center) = frame.two_line_row_centers(card_bounds);
            RoundFrame::draw_centered(
                display,
                &option.label,
                label_center,
                frame.caption_font(),
                WHITE,
            )?;
            let round_subtitle_color = if is_selected {
                COLOR_ROUND_SELECTED_SUBTITLE
            } else {
                COLOR_MUTED_TEXT
            };
            return RoundFrame::draw_centered(
                display,
                &option.subtitle,
                subtitle_center,
                frame.detail_font(),
                round_subtitle_color,
            );
        }

        // Radio button
        let radio_x = card_bounds.top_left.x + RADIO_INSET_X;
        let radio_y = card_bounds.top_left.y + (OPTION_CARD_HEIGHT_PX / 2) as i32;

        // Outer circle
        Circle::new(
            Point::new(
                radio_x - (RADIO_OUTER_DIAMETER / 2) as i32,
                radio_y - (RADIO_OUTER_DIAMETER / 2) as i32,
            ),
            RADIO_OUTER_DIAMETER,
        )
        .into_styled(
            PrimitiveStyleBuilder::new()
                .stroke_color(WHITE)
                .stroke_width(1)
                .build(),
        )
        .draw(display)?;

        // Inner fill when selected
        if is_selected {
            Circle::new(
                Point::new(
                    radio_x - (RADIO_INNER_DIAMETER / 2) as i32,
                    radio_y - (RADIO_INNER_DIAMETER / 2) as i32,
                ),
                RADIO_INNER_DIAMETER,
            )
            .into_styled(PrimitiveStyle::with_fill(WHITE))
            .draw(display)?;
        }

        // Label
        let label_x = radio_x + (RADIO_OUTER_DIAMETER / 2) as i32 + LABEL_GAP_X;
        let label_y = card_bounds.top_left.y + LABEL_BASELINE_PX;
        Text::with_alignment(
            &option.label,
            Point::new(label_x, label_y),
            MonoTextStyle::new(&FONT_6X10, WHITE),
            Alignment::Left,
        )
        .draw(display)?;

        // Subtitle
        Text::with_alignment(
            &option.subtitle,
            Point::new(label_x, label_y + SUBTITLE_OFFSET_PX),
            MonoTextStyle::new(&FONT_6X10, subtitle_color),
            Alignment::Left,
        )
        .draw(display)?;

        Ok(())
    }
}

impl<const N: usize> OptionSelector<N> {
    fn draw_title<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        if let Some(frame) = self.round {
            let font = frame.caption_font();
            let center = Point::new(
                frame.center().x,
                self.origin.y + (font.character_size.height / 2) as i32,
            );
            return RoundFrame::draw_centered(display, &self.title, center, font, WHITE);
        }
        Text::with_alignment(
            &self.title,
            Point::new(
                self.origin.x + TITLE_INSET_X,
                self.origin.y + TITLE_BASELINE_PX,
            ),
            MonoTextStyle::new(&FONT_6X10, WHITE),
            Alignment::Left,
        )
        .draw(display)?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Drawable
// ---------------------------------------------------------------------------

impl<const N: usize> Drawable for OptionSelector<N> {
    fn draw<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        self.draw_title(display)?;

        // Option cards
        for (i, option) in self.options.iter().enumerate() {
            let card_bounds = self.option_bounds(i);
            let is_selected = i == self.selected;
            let is_pressed = self.pressed == Some(i);
            self.draw_option_card(display, card_bounds, is_selected, is_pressed, option)?;
        }

        Ok(())
    }

    fn bounds(&self) -> Rectangle {
        Rectangle::new(self.origin, Size::new(self.width, self.total_height()))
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

    fn dirty_region(&self) -> Option<DirtyRegion> {
        if self.dirty {
            Some(DirtyRegion::new(self.bounds()))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::core::TouchPoint;

    const CARD_X: u16 = 40;
    const FIRST_CARD_Y: u16 = (TITLE_HEIGHT_PX + OPTION_CARD_HEIGHT_PX / 2) as u16;
    const SECOND_CARD_Y: u16 = FIRST_CARD_Y + (OPTION_CARD_HEIGHT_PX + OPTION_CARD_GAP_PX) as u16;

    fn selector() -> OptionSelector<2> {
        let mut selector = OptionSelector::<2>::new(Point::zero(), 200, "Unit", 0);
        selector.add_option("Celsius", "Metric");
        selector.add_option("Fahrenheit", "Imperial");
        selector
    }

    #[test]
    fn selection_changes_on_release_not_press() {
        let mut selector = selector();
        let at = TouchPoint::new(CARD_X, SECOND_CARD_Y);
        assert_eq!(selector.handle_touch(TouchEvent::Press(at)), None);
        assert_eq!(selector.selected(), 0);
        assert_eq!(selector.handle_touch(TouchEvent::Release(at)), Some(1));
        assert_eq!(selector.selected(), 1);
    }

    #[test]
    fn dragging_a_card_scrolls_instead_of_selecting() {
        let mut selector = selector();
        let start = TouchPoint::new(CARD_X, SECOND_CARD_Y);
        let moved = TouchPoint::new(CARD_X, SECOND_CARD_Y - FIRST_CARD_Y);
        selector.handle_touch(TouchEvent::Press(start));
        selector.handle_touch(TouchEvent::Drag(moved));
        assert_eq!(selector.handle_touch(TouchEvent::Release(moved)), None);
        assert_eq!(selector.selected(), 0);
    }

    #[test]
    fn small_jitter_still_counts_as_a_tap() {
        let mut selector = selector();
        let start = TouchPoint::new(CARD_X, SECOND_CARD_Y);
        let jitter = TouchPoint::new(CARD_X + 2, SECOND_CARD_Y + 2);
        selector.handle_touch(TouchEvent::Press(start));
        selector.handle_touch(TouchEvent::Drag(jitter));
        assert_eq!(selector.handle_touch(TouchEvent::Release(jitter)), Some(1));
    }
}
