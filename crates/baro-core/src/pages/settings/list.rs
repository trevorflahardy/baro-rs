// src/pages/settings/list.rs
//! Settings page — a scrollable list of category rows.
//!
//! Each row navigates to a sub-settings page. Currently implemented:
//! - **Display** → `DisplaySettingsPage` (home page mode selector)
//! - **Monitor** → `MonitorPage` (live sensor feed + storage log)

use embedded_graphics::Drawable as EgDrawable;
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::iso_8859_1::FONT_6X10;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle, RoundedRectangle};
use embedded_graphics::text::{Alignment, Text};

use crate::display_profile::DisplayProfile;
use crate::pages::page::Page;
use crate::ui::Drawable;
use crate::ui::core::{Action, PageEvent, PageId, TouchEvent, Touchable};
use crate::ui::layouts::{ScrollDirection, ScrollableContainer};
use crate::ui::round::RoundFrame;
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND, WHITE, is_compact_width};

// ---------------------------------------------------------------------------
// Layout constants
// ---------------------------------------------------------------------------

/// Height of the top header bar
const HEADER_HEIGHT_PX: u32 = 36;

/// Corner radius for rounded elements
const CORNER_RADIUS: u32 = 12;

/// Height of each category row
const ROW_HEIGHT_PX: u32 = 40;

/// Vertical gap between rows
const ROW_GAP_PX: u32 = 2;

/// Touch target width for the back button
const BACK_TOUCH_WIDTH: u32 = 44;

/// Horizontal spacing of the rows on regular and compact (narrow) pages.
const REGULAR_ROW_INSETS: RowInsets = RowInsets {
    list_padding_x: 8,
    text_inset_x: 12,
    chevron_inset_x: 14,
};
const COMPACT_ROW_INSETS: RowInsets = RowInsets {
    list_padding_x: 4,
    text_inset_x: 8,
    chevron_inset_x: 6,
};

/// Baseline of the row label below the row top
const ROW_LABEL_BASELINE_PX: i32 = 16;

/// Baseline distance from the label to the subtitle
const ROW_SUBTITLE_OFFSET_PX: i32 = 14;

/// Vertical padding at top of scroll content
const LIST_PADDING_TOP: u32 = 4;

/// Pill corner radius for rows
const PILL_CORNER_RADIUS: u32 = 6;

/// Title shown in the header
const PAGE_TITLE: &str = "SETTINGS";

/// Header text color (muted)
const COLOR_HEADER_TEXT: Rgb565 = Rgb565::new(20, 40, 20);

/// Muted text for secondary labels
const COLOR_MUTED_TEXT: Rgb565 = Rgb565::new(18, 36, 18);

/// Horizontal spacing of a row, chosen from the page width.
struct RowInsets {
    /// Gap between the page edge and the row pill
    list_padding_x: u32,
    /// Gap between the pill edge and the label / subtitle
    text_inset_x: i32,
    /// Gap between the pill's right edge and the chevron
    chevron_inset_x: i32,
}

impl RowInsets {
    fn for_width(width_px: u32) -> &'static Self {
        if is_compact_width(width_px) {
            &COMPACT_ROW_INSETS
        } else {
            &REGULAR_ROW_INSETS
        }
    }
}

// ---------------------------------------------------------------------------
// Category definition
// ---------------------------------------------------------------------------

/// A category row in the settings list.
struct SettingsCategory {
    label: &'static str,
    subtitle: &'static str,
    target: PageId,
}

const CATEGORIES: &[SettingsCategory] = &[
    SettingsCategory {
        label: "Display",
        subtitle: "Home page style, units",
        target: PageId::DisplaySettings,
    },
    SettingsCategory {
        label: "Monitor",
        subtitle: "Live sensor & log feed",
        target: PageId::Monitor,
    },
];

// ---------------------------------------------------------------------------
// SettingsPage
// ---------------------------------------------------------------------------

/// Settings page displaying a vertical list of tappable category rows.
pub struct SettingsPage {
    bounds: Rectangle,
    /// Set on round panels, which use the centred, chord-aware layout.
    round: Option<RoundFrame>,
    insets: &'static RowInsets,
    /// Row height: fixed on rectangular panels, font-derived on round ones.
    row_height: u32,
    scroll: ScrollableContainer,
    dirty: bool,
}

impl SettingsPage {
    /// Create the page for the panel described by `profile`.
    pub fn new(profile: DisplayProfile) -> Self {
        let bounds = profile.bounds();
        let round = RoundFrame::new(profile);
        let scroll_viewport = match round {
            Some(frame) => frame.content_strip(),
            None => Self::scroll_viewport(bounds),
        };
        let row_height = round.map_or(ROW_HEIGHT_PX, |frame| frame.two_line_row_height());
        let content_height = Self::content_height(CATEGORIES.len(), row_height);
        let scroll = ScrollableContainer::new(
            scroll_viewport,
            Size::new(scroll_viewport.size.width, content_height),
            ScrollDirection::Vertical,
        );

        Self {
            bounds,
            round,
            insets: RowInsets::for_width(bounds.size.width),
            row_height,
            scroll,
            dirty: true,
        }
    }

    /// Kept for API compatibility with existing callers.
    pub fn init(&mut self) {
        self.dirty = true;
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

    /// Total content height for the given number of rows.
    fn content_height(count: usize, row_height: u32) -> u32 {
        LIST_PADDING_TOP + count as u32 * (row_height + ROW_GAP_PX)
    }

    /// Calculate the bounding rectangle of a category row by index (in content space).
    fn row_content_y(&self, index: usize) -> i32 {
        self.list_offset_y()
            + LIST_PADDING_TOP as i32
            + (index as u32 * (self.row_height + ROW_GAP_PX)) as i32
    }

    /// On round panels a list shorter than the viewport is centred
    /// vertically, where the circle is widest.
    fn list_offset_y(&self) -> i32 {
        if self.round.is_none() {
            return 0;
        }
        let spare = self
            .scroll
            .viewport()
            .size
            .height
            .saturating_sub(Self::content_height(CATEGORIES.len(), self.row_height));
        (spare / 2) as i32
    }

    /// Row bounds on screen, adjusted for scroll offset.
    fn row_screen_bounds(&self, index: usize) -> Rectangle {
        let viewport = self.scroll.viewport();
        let scroll_y = self.scroll.scroll_offset().y;
        let y = viewport.top_left.y + self.row_content_y(index) - scroll_y;
        if let Some(frame) = self.round {
            return frame.row(y, self.row_height);
        }
        let padding_x = self.insets.list_padding_x;
        let x = viewport.top_left.x + padding_x as i32;
        let width = viewport.size.width.saturating_sub(padding_x * 2);
        Rectangle::new(Point::new(x, y), Size::new(width, ROW_HEIGHT_PX))
    }

    /// Check if a row is at least partially visible in the viewport.
    fn is_row_visible(&self, index: usize) -> bool {
        let bounds = self.row_screen_bounds(index);
        let viewport = self.scroll.viewport();
        let row_top = bounds.top_left.y;
        let row_bottom = row_top + self.row_height as i32;
        let vp_top = viewport.top_left.y;
        let vp_bottom = vp_top + viewport.size.height as i32;
        row_bottom > vp_top && row_top < vp_bottom
    }

    fn draw_header<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        let header_rect = Rectangle::new(
            self.bounds.top_left,
            Size::new(self.bounds.size.width, HEADER_HEIGHT_PX),
        );

        RoundedRectangle::with_equal_corners(header_rect, Size::new(CORNER_RADIUS, CORNER_RADIUS))
            .into_styled(PrimitiveStyle::with_fill(COLOR_FOREGROUND))
            .draw(display)?;

        let text_y = self.bounds.top_left.y + (HEADER_HEIGHT_PX / 2 + 4) as i32;

        // Back arrow (top-left)
        Text::with_alignment(
            "<",
            Point::new(self.bounds.top_left.x + 12, text_y),
            MonoTextStyle::new(&FONT_6X10, WHITE),
            Alignment::Left,
        )
        .draw(display)?;

        // Title
        Text::with_alignment(
            PAGE_TITLE,
            Point::new(self.bounds.top_left.x + 30, text_y),
            MonoTextStyle::new(&FONT_6X10, COLOR_HEADER_TEXT),
            Alignment::Left,
        )
        .draw(display)?;

        Ok(())
    }

    fn draw_row<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        index: usize,
        category: &SettingsCategory,
    ) -> Result<(), D::Error> {
        if !self.is_row_visible(index) {
            return Ok(());
        }

        let bounds = self.row_screen_bounds(index);
        let insets = RowInsets::for_width(bounds.size.width);

        // Row background
        RoundedRectangle::with_equal_corners(
            bounds,
            Size::new(PILL_CORNER_RADIUS, PILL_CORNER_RADIUS),
        )
        .into_styled(PrimitiveStyle::with_fill(COLOR_FOREGROUND))
        .draw(display)?;

        if let Some(frame) = self.round {
            return Self::draw_round_row_text(display, &frame, bounds, category);
        }

        // Label (left)
        let text_x = bounds.top_left.x + insets.text_inset_x;
        let label_y = bounds.top_left.y + ROW_LABEL_BASELINE_PX;
        Text::with_alignment(
            category.label,
            Point::new(text_x, label_y),
            MonoTextStyle::new(&FONT_6X10, WHITE),
            Alignment::Left,
        )
        .draw(display)?;

        // Subtitle (below label)
        let subtitle_y = label_y + ROW_SUBTITLE_OFFSET_PX;
        Text::with_alignment(
            category.subtitle,
            Point::new(text_x, subtitle_y),
            MonoTextStyle::new(&FONT_6X10, COLOR_MUTED_TEXT),
            Alignment::Left,
        )
        .draw(display)?;

        // Chevron ">" on right
        let right_x = bounds.top_left.x + bounds.size.width as i32 - insets.chevron_inset_x;
        Text::with_alignment(
            ">",
            Point::new(right_x, bounds.top_left.y + (ROW_HEIGHT_PX / 2 + 4) as i32),
            MonoTextStyle::new(&FONT_6X10, COLOR_MUTED_TEXT),
            Alignment::Right,
        )
        .draw(display)?;

        Ok(())
    }

    /// Round panels centre the label over its subtitle; the whole pill is
    /// the tap target, so no chevron is needed.
    fn draw_round_row_text<D: DrawTarget<Color = Rgb565>>(
        display: &mut D,
        frame: &RoundFrame,
        bounds: Rectangle,
        category: &SettingsCategory,
    ) -> Result<(), D::Error> {
        let (label_center, subtitle_center) = frame.two_line_row_centers(bounds);
        RoundFrame::draw_centered(
            display,
            category.label,
            label_center,
            frame.caption_font(),
            WHITE,
        )?;
        RoundFrame::draw_centered(
            display,
            category.subtitle,
            subtitle_center,
            frame.detail_font(),
            COLOR_MUTED_TEXT,
        )
    }
}

// ---------------------------------------------------------------------------
// Page trait
// ---------------------------------------------------------------------------

impl Page for SettingsPage {
    fn id(&self) -> PageId {
        PageId::Settings
    }

    fn title(&self) -> &str {
        "Settings"
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        match event {
            TouchEvent::Press(point) => {
                let pt = point.to_point();

                // Back button (top-left of header)
                let back_rect = match self.round {
                    Some(frame) => frame.header_zone(),
                    None => Rectangle::new(
                        self.bounds.top_left,
                        Size::new(BACK_TOUCH_WIDTH, HEADER_HEIGHT_PX),
                    ),
                };
                if back_rect.contains(pt) {
                    return Some(Action::GoBack);
                }

                // Check each category row (using screen bounds)
                let in_list = self.scroll.viewport().contains(pt);
                for (i, category) in CATEGORIES.iter().enumerate() {
                    if in_list && self.row_screen_bounds(i).contains(pt) {
                        return Some(Action::NavigateToPage(category.target));
                    }
                }

                // Start tracking for potential drag
                self.scroll.handle_touch(event);
            }
            TouchEvent::Drag(_) => {
                self.scroll.handle_touch(event);
                self.dirty = true;
            }
            TouchEvent::Release(_) => {
                self.scroll.handle_touch(event);
            }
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

impl Drawable for SettingsPage {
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

        // Rows scrolled partly out of the viewport must not spill over the
        // header or past the page.
        let mut list_area = display.clipped(&self.scroll.viewport());
        for (i, category) in CATEGORIES.iter().enumerate() {
            self.draw_row(&mut list_area, i, category)?;
        }

        // Draw scrollbar indicators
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
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
    }
}
