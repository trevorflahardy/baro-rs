// src/pages/settings/display.rs
//! Display settings sub-page with home page mode and temperature unit selectors.
//!
//! Uses [`OptionSelector`] for radio-button style selection of Outdoor vs Home
//! mode and Celsius vs Fahrenheit. Tapping an option (press and release
//! without dragging) emits `Action::UpdateHomePageMode` or
//! `Action::UpdateTemperatureUnit`; dragging anywhere scrolls the page.

use embedded_graphics::Drawable as EgDrawable;
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::iso_8859_1::FONT_6X10;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle, RoundedRectangle};
use embedded_graphics::text::{Alignment, Text};

use crate::config::{HomePageMode, TemperatureUnit};
use crate::display_profile::DisplayProfile;
use crate::pages::page::Page;
use crate::ui::Drawable;
use crate::ui::components::OptionSelector;
use crate::ui::core::{Action, PageEvent, PageId, TouchEvent, Touchable};
use crate::ui::layouts::{ScrollDirection, ScrollableContainer};
use crate::ui::round::RoundFrame;
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND};

// ---------------------------------------------------------------------------
// Layout constants
// ---------------------------------------------------------------------------

/// Height of the header bar
const HEADER_HEIGHT_PX: u32 = 36;

/// Corner radius for the header
const HEADER_CORNER_RADIUS: u32 = 12;

/// Horizontal padding inside the scroll viewport
const PADDING_X: u32 = 8;

/// Vertical padding at top of scroll content
const CONTENT_PADDING_TOP: u32 = 8;

/// Gap between the two selector sections
const SECTION_GAP_PX: u32 = 8;

/// Header text color (muted)
const COLOR_HEADER_TEXT: Rgb565 = Rgb565::new(20, 40, 20);

/// Back button touch target width
const BACK_TOUCH_WIDTH: u32 = 44;

/// Title shown in the header
const PAGE_TITLE: &str = "DISPLAY";

// ---------------------------------------------------------------------------
// DisplaySettingsPage
// ---------------------------------------------------------------------------

pub struct DisplaySettingsPage {
    bounds: Rectangle,
    /// Set on round panels, which use the centred, chord-aware layout.
    round: Option<RoundFrame>,
    scroll: ScrollableContainer,
    mode_selector: OptionSelector<2>,
    temp_selector: OptionSelector<2>,
    dirty: bool,
}

impl DisplaySettingsPage {
    /// Create the page for the panel described by `profile`.
    pub fn new(
        profile: DisplayProfile,
        current_mode: HomePageMode,
        current_temp_unit: TemperatureUnit,
    ) -> Self {
        let bounds = profile.bounds();
        let round = RoundFrame::new(profile);
        let scroll_viewport = match round {
            Some(frame) => frame.content_strip(),
            None => Self::scroll_viewport(bounds),
        };
        let card_width = scroll_viewport.size.width.saturating_sub(PADDING_X * 2);

        let mode_index = match current_mode {
            HomePageMode::Outdoor => 0,
            HomePageMode::Home => 1,
        };
        let temp_index = match current_temp_unit {
            TemperatureUnit::Celsius => 0,
            TemperatureUnit::Fahrenheit => 1,
        };

        let mut mode_selector =
            OptionSelector::<2>::new(Point::zero(), card_width, "Home Page Style", mode_index);
        mode_selector.add_option("Outdoor", "Status dashboard");
        mode_selector.add_option("Home", "Mini-graph grid");
        if let Some(frame) = round {
            mode_selector = mode_selector.with_round_frame(frame);
        }

        let mut temp_selector =
            OptionSelector::<2>::new(Point::zero(), card_width, "Temperature Unit", temp_index);
        temp_selector.add_option("Celsius", "Metric (°C)");
        temp_selector.add_option("Fahrenheit", "Imperial (°F)");
        if let Some(frame) = round {
            temp_selector = temp_selector.with_round_frame(frame);
        }

        let total_content_height = CONTENT_PADDING_TOP
            + mode_selector.total_height()
            + SECTION_GAP_PX
            + temp_selector.total_height()
            + SECTION_GAP_PX;

        let scroll = ScrollableContainer::new(
            scroll_viewport,
            Size::new(scroll_viewport.size.width, total_content_height),
            ScrollDirection::Vertical,
        );

        let mut page = Self {
            bounds,
            round,
            scroll,
            mode_selector,
            temp_selector,
            dirty: true,
        };
        page.update_selector_origins();
        page
    }

    /// The scrollable viewport below the header.
    fn scroll_viewport(bounds: Rectangle) -> Rectangle {
        Rectangle::new(
            Point::new(
                bounds.top_left.x,
                bounds.top_left.y + HEADER_HEIGHT_PX as i32,
            ),
            Size::new(
                bounds.size.width,
                bounds.size.height.saturating_sub(HEADER_HEIGHT_PX),
            ),
        )
    }

    /// Recompute selector origins from the current scroll offset.
    fn update_selector_origins(&mut self) {
        let viewport = self.scroll.viewport();
        let scroll_y = self.scroll.scroll_offset().y;
        let x = viewport.top_left.x + PADDING_X as i32;
        let base_y = viewport.top_left.y - scroll_y;

        let mode_y = base_y + CONTENT_PADDING_TOP as i32;
        self.mode_selector.set_origin(Point::new(x, mode_y));

        let temp_y = mode_y + self.mode_selector.total_height() as i32 + SECTION_GAP_PX as i32;
        self.temp_selector.set_origin(Point::new(x, temp_y));
    }

    /// Back button touch bounds: top-left of the header, or the whole top
    /// cap on round panels.
    fn back_touch_bounds(&self) -> Rectangle {
        match self.round {
            Some(frame) => frame.header_zone(),
            None => Rectangle::new(
                self.bounds.top_left,
                Size::new(BACK_TOUCH_WIDTH, HEADER_HEIGHT_PX),
            ),
        }
    }

    fn refresh_dirty(&mut self) {
        if self.mode_selector.is_dirty() || self.temp_selector.is_dirty() {
            self.dirty = true;
        }
    }

    /// Forward a release to the selectors and turn a completed tap into the
    /// matching settings action.
    fn handle_release(&mut self, event: TouchEvent) -> Option<Action> {
        let mode_choice = self.mode_selector.handle_touch(event);
        let temp_choice = self.temp_selector.handle_touch(event);
        self.scroll.handle_touch(event);
        self.update_selector_origins();
        self.refresh_dirty();

        if let Some(index) = mode_choice {
            let mode = match index {
                0 => HomePageMode::Outdoor,
                _ => HomePageMode::Home,
            };
            return Some(Action::UpdateHomePageMode(mode));
        }
        temp_choice.map(|index| {
            let unit = match index {
                0 => TemperatureUnit::Celsius,
                _ => TemperatureUnit::Fahrenheit,
            };
            Action::UpdateTemperatureUnit(unit)
        })
    }

    fn draw_header<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        let header_rect = Rectangle::new(
            self.bounds.top_left,
            Size::new(self.bounds.size.width, HEADER_HEIGHT_PX),
        );

        RoundedRectangle::with_equal_corners(
            header_rect,
            Size::new(HEADER_CORNER_RADIUS, HEADER_CORNER_RADIUS),
        )
        .into_styled(PrimitiveStyle::with_fill(COLOR_FOREGROUND))
        .draw(display)?;

        let text_y = self.bounds.top_left.y + (HEADER_HEIGHT_PX / 2 + 4) as i32;

        // Back arrow
        Text::with_alignment(
            "<",
            Point::new(self.bounds.top_left.x + 12, text_y),
            MonoTextStyle::new(&FONT_6X10, COLOR_HEADER_TEXT),
            Alignment::Left,
        )
        .draw(display)?;

        // Title
        Text::with_alignment(
            PAGE_TITLE,
            Point::new(self.bounds.top_left.x + 28, text_y),
            MonoTextStyle::new(&FONT_6X10, COLOR_HEADER_TEXT),
            Alignment::Left,
        )
        .draw(display)?;

        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Page trait
// ---------------------------------------------------------------------------

impl Page for DisplaySettingsPage {
    fn id(&self) -> PageId {
        PageId::DisplaySettings
    }

    fn title(&self) -> &str {
        "Display"
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        match event {
            TouchEvent::Press(point) => {
                let pt = point.to_point();

                // Back button (in header, not scrollable)
                if self.back_touch_bounds().contains(pt) {
                    return Some(Action::GoBack);
                }

                self.update_selector_origins();

                // Option cards scrolled out of the viewport are not on screen,
                // so they cannot be tapped. A press on a card may still turn
                // into a drag, so the scroll container always sees it too.
                if self.scroll.viewport().contains(pt) {
                    self.mode_selector.handle_touch(event);
                    self.temp_selector.handle_touch(event);
                }
                self.scroll.handle_touch(event);
                self.refresh_dirty();
            }
            TouchEvent::Drag(_) => {
                // A drag past the tap slop cancels the card press.
                self.mode_selector.handle_touch(event);
                self.temp_selector.handle_touch(event);
                self.scroll.handle_touch(event);
                // Scrolling moves the cards; keep their origins in step.
                self.update_selector_origins();
                self.refresh_dirty();
            }
            TouchEvent::Release(_) => return self.handle_release(event),
        }
        None
    }

    fn update(&mut self) {}

    fn on_event(&mut self, _event: &PageEvent) -> bool {
        false
    }

    fn draw_page<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
    ) -> Result<(), D::Error> {
        Drawable::draw(self, display)
    }

    fn bounds(&self) -> Rectangle {
        Drawable::bounds(self)
    }

    fn is_dirty(&self) -> bool {
        Drawable::is_dirty(self)
    }

    fn mark_clean(&mut self) {
        Drawable::mark_clean(self)
    }

    fn mark_dirty(&mut self) {
        Drawable::mark_dirty(self)
    }
}

// ---------------------------------------------------------------------------
// Drawable
// ---------------------------------------------------------------------------

impl Drawable for DisplaySettingsPage {
    fn draw<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        if !self.dirty {
            return Ok(());
        }

        match self.round {
            Some(frame) => {
                frame.draw_background(display)?;
                frame.draw_title(display, PAGE_TITLE, true, COLOR_HEADER_TEXT)?;
            }
            None => {
                display.clear(COLOR_BACKGROUND)?;
                self.draw_header(display)?;
            }
        }

        // Cards scrolled partly out of the viewport must not spill over the
        // header or past the page.
        let mut list_area = display.clipped(&self.scroll.viewport());
        self.mode_selector.draw(&mut list_area)?;
        self.temp_selector.draw(&mut list_area)?;

        // Scrollbar indicators
        match self.round {
            Some(frame) => frame.draw_scroll_rim(display, &self.scroll)?,
            None => self.scroll.draw(display)?,
        }

        Ok(())
    }

    fn bounds(&self) -> Rectangle {
        self.bounds
    }

    fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn mark_clean(&mut self) {
        self.dirty = false;
        self.mode_selector.mark_clean();
        self.temp_selector.mark_clean();
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
    }
}
