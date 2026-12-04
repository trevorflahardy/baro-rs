//! Shared layout and chrome for pages on round panels.
//!
//! A round page is not a rectangle squeezed into the inscribed square: it uses
//! the whole circle, with the visual language of the dial home page. Titles sit
//! centred under the top of the bezel, content is centred in rows whose width
//! follows the chord at their height, accents (title rim, scroll position,
//! quality) are arcs that hug the bezel, and a tap on the top cap goes back.
//!
//! Every vertical position is a percentage of the panel diameter measured from
//! the top, so the same page fits a 240 px and a 360 px panel. Pages ask
//! [`RoundFrame::band`] for the widest bezel-safe rectangle at a height instead
//! of doing any trigonometry themselves.

use embedded_graphics::mono_font::iso_8859_1::{FONT_6X10, FONT_8X13, FONT_10X20};
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Arc, PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};

use crate::display_profile::DisplayProfile;
use crate::ui::layouts::ScrollableContainer;
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_STROKE, LIGHT_GRAY};

/// Centre of the page title, in percent of the diameter from the top.
const TITLE_CENTER_PERCENT: u32 = 14;

/// Top of the content area (and bottom of the back-tap cap).
const CONTENT_TOP_PERCENT: u32 = 22;

/// Bottom of the content area (and top of the footer cap).
const CONTENT_BOTTOM_PERCENT: u32 = 85;

/// Centre of a footer label or icon.
const FOOTER_CENTER_PERCENT: u32 = 91;

/// Gap kept between content and the bezel, in percent of the diameter.
const SIDE_MARGIN_PERCENT: u32 = 4;

/// Widest a list row may grow, in percent of the diameter. Rows spanning the
/// full chord at the equator read as banners rather than list items.
const ROW_MAX_WIDTH_PERCENT: u32 = 78;

/// Padding above, between and below the lines of a two-line row.
const ROW_LINE_PADDING_PX: u32 = 5;

/// Panels at least this wide use the large caption font (matches the dial).
const LARGE_PANEL_MIN_DIAMETER_PX: u32 = 300;

/// Thin rim accent stroke as a fraction of the diameter, and its minimum.
const RIM_STROKE_DIVISOR: u32 = 80;
const RIM_MIN_STROKE_PX: u32 = 2;

/// Thick rim (quality gauge) stroke, matching the dial's gauge ring.
const GAUGE_RIM_STROKE_DIVISOR: u32 = 24;
const GAUGE_RIM_MIN_STROKE_PX: u32 = 4;

/// Title rim: an arc over the top of the bezel, centred on 12 o'clock.
/// Angles are clockwise from 3 o'clock, as embedded-graphics draws them.
const TITLE_RIM_START_DEG: f32 = 225.0;
const TITLE_RIM_SWEEP_DEG: f32 = 90.0;

/// Scroll track: an arc on the right of the bezel, centred on 3 o'clock.
const SCROLL_RIM_START_DEG: f32 = -40.0;
const SCROLL_RIM_SWEEP_DEG: f32 = 80.0;

/// Shortest thumb drawn on the scroll track, in degrees.
const SCROLL_THUMB_MIN_SWEEP_DEG: f32 = 8.0;

/// Back arrow drawn before titles of pages that can go back.
const BACK_ARROW: &str = "<";

/// Gap between the back arrow and the title, in glyphs.
const BACK_ARROW_GAP_GLYPHS: u32 = 1;

/// Layout helper for a page drawn on a round panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoundFrame {
    profile: DisplayProfile,
}

impl RoundFrame {
    /// A frame for `profile`, or `None` if the panel is rectangular.
    pub fn new(profile: DisplayProfile) -> Option<Self> {
        profile.is_round().then_some(Self { profile })
    }

    pub fn profile(&self) -> DisplayProfile {
        self.profile
    }

    pub fn diameter(&self) -> u32 {
        self.profile.diameter_px()
    }

    pub fn center(&self) -> Point {
        self.profile.center()
    }

    /// The y coordinate `percent` of the diameter below the top of the panel.
    pub fn y_at(&self, percent: u32) -> i32 {
        (self.diameter() * percent / 100) as i32
    }

    /// Gap kept between content and the bezel.
    pub fn side_margin(&self) -> u32 {
        self.diameter() * SIDE_MARGIN_PERCENT / 100
    }

    /// Widest bezel-safe rectangle `height_px` tall starting at `top_y`.
    pub fn band(&self, top_y: i32, height_px: u32) -> Rectangle {
        self.profile.safe_band(top_y, height_px, self.side_margin())
    }

    /// Widest bezel-safe rectangle between two percentages of the diameter.
    pub fn band_between(&self, top_percent: u32, bottom_percent: u32) -> Rectangle {
        let top = self.y_at(top_percent);
        let height = (self.y_at(bottom_percent) - top).max(0) as u32;
        self.band(top, height)
    }

    /// List row `height_px` tall at `top_y`: centred, bezel-safe and no
    /// wider than a comfortable reading width.
    pub fn row(&self, top_y: i32, height_px: u32) -> Rectangle {
        let band = self.band(top_y, height_px);
        let max_width = self.diameter() * ROW_MAX_WIDTH_PERCENT / 100;
        if band.size.width <= max_width {
            return band;
        }
        let left = self.center().x - (max_width / 2) as i32;
        Rectangle::new(Point::new(left, top_y), Size::new(max_width, height_px))
    }

    /// Height of a row holding one caption line over one detail line.
    pub fn two_line_row_height(&self) -> u32 {
        self.caption_font().character_size.height
            + self.detail_font().character_size.height
            + ROW_LINE_PADDING_PX * 3
    }

    /// Centres of the caption and detail lines of a two-line row.
    pub fn two_line_row_centers(&self, row: Rectangle) -> (Point, Point) {
        let caption_height = self.caption_font().character_size.height;
        let detail_height = self.detail_font().character_size.height;
        let x = row.center().x;
        let caption_y = row.top_left.y + (ROW_LINE_PADDING_PX + caption_height / 2) as i32;
        let detail_y =
            row.top_left.y + (ROW_LINE_PADDING_PX * 2 + caption_height + detail_height / 2) as i32;
        (Point::new(x, caption_y), Point::new(x, detail_y))
    }

    /// Full-width strip between two y coordinates. The bezel clips its ends,
    /// so it suits backgrounds and clipping regions, not content.
    pub fn strip(&self, top_y: i32, bottom_y: i32) -> Rectangle {
        let height = (bottom_y - top_y).max(0) as u32;
        Rectangle::new(
            Point::new(0, top_y),
            Size::new(self.profile.width_px() as u32, height),
        )
    }

    /// Top of the content area, below the title.
    pub fn content_top(&self) -> i32 {
        self.y_at(CONTENT_TOP_PERCENT)
    }

    /// Bottom of the content area, above the footer.
    pub fn content_bottom(&self) -> i32 {
        self.y_at(CONTENT_BOTTOM_PERCENT)
    }

    /// Full-width strip holding the page's main content.
    pub fn content_strip(&self) -> Rectangle {
        self.strip(self.content_top(), self.content_bottom())
    }

    /// Tap zone of the top cap: "back" on pages that have one.
    pub fn header_zone(&self) -> Rectangle {
        self.strip(0, self.content_top())
    }

    /// Tap zone of the bottom cap.
    pub fn footer_zone(&self) -> Rectangle {
        self.strip(self.content_bottom(), self.profile.height_px() as i32)
    }

    /// Whether this panel is large enough for the large caption font.
    pub fn is_large(&self) -> bool {
        self.diameter() >= LARGE_PANEL_MIN_DIAMETER_PX
    }

    /// Font for titles and captions.
    pub fn caption_font(&self) -> &'static MonoFont<'static> {
        if self.is_large() {
            &FONT_10X20
        } else {
            &FONT_6X10
        }
    }

    /// Font for secondary text under a caption.
    pub fn detail_font(&self) -> &'static MonoFont<'static> {
        if self.is_large() {
            &FONT_8X13
        } else {
            &FONT_6X10
        }
    }

    /// Draw `text` in `font` centred (both ways) on `center`.
    pub fn draw_centered<D: DrawTarget<Color = Rgb565>>(
        display: &mut D,
        text: &str,
        center: Point,
        font: &MonoFont<'_>,
        color: Rgb565,
    ) -> Result<(), D::Error> {
        let style = TextStyleBuilder::new()
            .alignment(Alignment::Center)
            .baseline(Baseline::Middle)
            .build();
        Text::with_text_style(text, center, MonoTextStyle::new(font, color), style)
            .draw(display)?;
        Ok(())
    }

    /// Clear the whole panel to the page background.
    pub fn draw_background<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
    ) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)
    }

    /// Draw the centred page title under a thin rim accent, with a back
    /// arrow before it when `has_back` is set.
    pub fn draw_title<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        title: &str,
        has_back: bool,
        color: Rgb565,
    ) -> Result<(), D::Error> {
        self.draw_rim(
            display,
            TITLE_RIM_START_DEG,
            TITLE_RIM_SWEEP_DEG,
            COLOR_STROKE,
            self.thin_stroke(),
        )?;

        let font = self.caption_font();
        let glyph = (font.character_size.width + font.character_spacing) as i32;
        let title_width = title.chars().count() as i32 * glyph;
        let arrow_width = if has_back {
            (BACK_ARROW.len() as u32 + BACK_ARROW_GAP_GLYPHS) as i32 * glyph
        } else {
            0
        };
        let left = self.center().x - (title_width + arrow_width) / 2;
        let y = self.y_at(TITLE_CENTER_PERCENT);

        if has_back {
            self.draw_text_left(display, BACK_ARROW, Point::new(left, y), LIGHT_GRAY)?;
        }
        self.draw_text_left(display, title, Point::new(left + arrow_width, y), color)
    }

    /// Width available to a title (including any back arrow) without
    /// touching the bezel.
    pub fn title_room_px(&self) -> u32 {
        let height = self.caption_font().character_size.height;
        let top = self.y_at(TITLE_CENTER_PERCENT) - (height / 2) as i32;
        self.band(top, height).size.width
    }

    /// Draw `text` centred in the footer cap.
    pub fn draw_footer_label<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        text: &str,
        color: Rgb565,
    ) -> Result<(), D::Error> {
        let position = Point::new(self.center().x, self.y_at(FOOTER_CENTER_PERCENT));
        Self::draw_centered(display, text, position, self.caption_font(), color)
    }

    /// Draw the scroll position of `scroll` as a thumb on a right-hand arc.
    pub fn draw_scroll_rim<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        scroll: &ScrollableContainer,
    ) -> Result<(), D::Error> {
        let Some((start, length)) = scroll.vertical_thumb() else {
            return Ok(());
        };
        let stroke = self.thin_stroke();
        self.draw_rim(
            display,
            SCROLL_RIM_START_DEG,
            SCROLL_RIM_SWEEP_DEG,
            COLOR_STROKE,
            stroke,
        )?;
        let thumb_start = SCROLL_RIM_START_DEG + SCROLL_RIM_SWEEP_DEG * start;
        let thumb_sweep = (SCROLL_RIM_SWEEP_DEG * length).max(SCROLL_THUMB_MIN_SWEEP_DEG);
        self.draw_rim(display, thumb_start, thumb_sweep, LIGHT_GRAY, stroke)
    }

    /// Draw a thick bezel arc in the style of the dial's gauge ring.
    pub fn draw_gauge_rim<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        start_deg: f32,
        sweep_deg: f32,
        color: Rgb565,
    ) -> Result<(), D::Error> {
        let stroke = (self.diameter() / GAUGE_RIM_STROKE_DIVISOR).max(GAUGE_RIM_MIN_STROKE_PX);
        self.draw_rim(display, start_deg, sweep_deg, color, stroke)
    }

    /// Width of a thick gauge rim, so content can stay clear of it.
    pub fn gauge_rim_width(&self) -> u32 {
        (self.diameter() / GAUGE_RIM_STROKE_DIVISOR).max(GAUGE_RIM_MIN_STROKE_PX)
    }

    fn thin_stroke(&self) -> u32 {
        (self.diameter() / RIM_STROKE_DIVISOR).max(RIM_MIN_STROKE_PX)
    }

    /// Arc of `stroke` px whose outer edge runs along the bezel.
    fn draw_rim<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        start_deg: f32,
        sweep_deg: f32,
        color: Rgb565,
        stroke: u32,
    ) -> Result<(), D::Error> {
        Arc::with_center(
            self.center(),
            self.diameter().saturating_sub(stroke),
            start_deg.deg(),
            sweep_deg.deg(),
        )
        .into_styled(PrimitiveStyle::with_stroke(color, stroke))
        .draw(display)?;
        Ok(())
    }

    fn draw_text_left<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        text: &str,
        position: Point,
        color: Rgb565,
    ) -> Result<(), D::Error> {
        let style = TextStyleBuilder::new()
            .alignment(Alignment::Left)
            .baseline(Baseline::Middle)
            .build();
        Text::with_text_style(
            text,
            position,
            MonoTextStyle::new(self.caption_font(), color),
            style,
        )
        .draw(display)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_round_panels_get_a_frame() {
        assert!(RoundFrame::new(DisplayProfile::rectangular(320, 240)).is_none());
        assert!(RoundFrame::new(DisplayProfile::ROUND_240).is_some());
    }

    #[test]
    fn zones_stack_from_top_to_bottom() {
        let frame = RoundFrame::new(DisplayProfile::ROUND_240).expect("round");
        assert_eq!(frame.header_zone().size.height as i32, frame.content_top());
        assert_eq!(frame.content_strip().top_left.y, frame.content_top());
        assert_eq!(frame.footer_zone().top_left.y, frame.content_bottom());
        assert_eq!(
            frame.footer_zone().size.height,
            240 - frame.content_bottom() as u32
        );
    }

    #[test]
    fn bands_stay_inside_the_glass() {
        let frame = RoundFrame::new(DisplayProfile::round(360)).expect("round");
        let profile = frame.profile();
        for percent in (CONTENT_TOP_PERCENT..CONTENT_BOTTOM_PERCENT).step_by(5) {
            let band = frame.band(frame.y_at(percent), 20);
            let bottom_right = band.bottom_right().expect("band is not empty");
            assert!(profile.is_visible(band.top_left));
            assert!(profile.is_visible(bottom_right));
        }
    }

    #[test]
    fn rows_are_capped_and_centred() {
        let frame = RoundFrame::new(DisplayProfile::round(360)).expect("round");
        let equator = frame.center().y - 10;
        let row = frame.row(equator, 20);
        assert!(row.size.width < frame.band(equator, 20).size.width);
        // `Rectangle::center` rounds down for even widths.
        assert!((row.center().x - frame.center().x).abs() <= 1);
        let near_top = frame.row(frame.content_top(), 20);
        assert_eq!(near_top, frame.band(frame.content_top(), 20));
    }

    #[test]
    fn large_panels_use_the_large_caption_font() {
        let small = RoundFrame::new(DisplayProfile::ROUND_240).expect("round");
        let large = RoundFrame::new(DisplayProfile::round(360)).expect("round");
        assert_eq!(small.caption_font().character_size.height, 10);
        assert_eq!(large.caption_font().character_size.height, 20);
    }
}
