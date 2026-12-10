//! Settings index: a scrolling list of rows, each opening a panel.
//!
//! The list is longer than the round glass is tall, so it scrolls: drag it
//! up or down, tap a row to open its panel. A new panel is one more entry in
//! [`ENTRIES`].

extern crate alloc;
use alloc::string::String;

use embedded_graphics::primitives::Rectangle;

use crate::display_profile::DisplayProfile;
use crate::pages::page::Page;
use crate::ui::core::{Action, PageEvent, PageId, TouchEvent};
use crate::ui::gfx::{Canvas, Clip};
use crate::ui::kit::{Look, draw_header};
use crate::ui::list::{
    ListGesture, ROW_SIDE_MARGIN_REF_PX, RowText, ScrollList, Trailing, draw_row,
    draw_scroll_indicator,
};
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND};
use crate::wifi::{LinkState, WifiState};

const PAGE_TITLE: &str = "Settings";

/// One row of the index.
struct Entry {
    label: &'static str,
    /// Second line, when the row does not describe itself.
    subtitle: Option<&'static str>,
    target: PageId,
}

const ENTRIES: &[Entry] = &[
    Entry {
        label: "Wi-Fi",
        // Replaced by the state of the link once the radio reports it.
        subtitle: Some("Not connected"),
        target: PageId::Wifi,
    },
    Entry {
        label: "Display",
        subtitle: Some("Units and brightness"),
        target: PageId::DisplaySettings,
    },
    Entry {
        label: "Diagnostics",
        subtitle: Some("Sensors and device"),
        target: PageId::Diagnostics,
    },
    Entry {
        label: "Pattern",
        subtitle: Some("Screen and touch"),
        target: PageId::TestPattern,
    },
];

/// Index of the settings panels.
pub struct SettingsPage {
    look: Look,
    list: ScrollList,
    /// What the Wi-Fi row says under its label.
    wifi_summary: Option<String>,
    dirty: bool,
}

impl SettingsPage {
    pub fn new(profile: DisplayProfile) -> Self {
        let look = Look::new(profile);
        Self {
            look,
            list: ScrollList::below_header(&look, ENTRIES.len()),
            wifi_summary: None,
            dirty: true,
        }
    }

    /// The list of rows, for a caller that scrolls it.
    pub fn list(&self) -> &ScrollList {
        &self.list
    }

    fn subtitle(&self, entry: &'static Entry) -> Option<&str> {
        match (entry.target, &self.wifi_summary) {
            (PageId::Wifi, Some(summary)) => Some(summary.as_str()),
            _ => entry.subtitle,
        }
    }

    fn draw_rows<C: Canvas>(&self, canvas: &mut C) {
        let margin = self.look.px(ROW_SIDE_MARGIN_REF_PX);
        let mut clipped = Clip::new(canvas, self.list.viewport());
        for index in self.list.visible_rows() {
            let Some(entry) = ENTRIES.get(index) else {
                continue;
            };
            let bounds = self.list.row_bounds(index, &self.look.profile, margin);
            let text = RowText::new(entry.label, self.subtitle(entry));
            draw_row(
                &mut clipped,
                &self.look,
                bounds,
                COLOR_FOREGROUND,
                &text,
                Trailing::Chevron,
            );
        }
    }
}

/// One line on the state of the Wi-Fi link.
fn wifi_summary(state: &WifiState) -> String {
    match &state.link {
        LinkState::Connected { name, .. } => String::from(name.as_str()),
        LinkState::Joining(name) => alloc::format!("Joining {}", name.as_str()),
        LinkState::Failed { reason, .. } => String::from(reason.label()),
        LinkState::Idle => String::from("Not connected"),
    }
}

impl Page for SettingsPage {
    fn id(&self) -> PageId {
        PageId::Settings
    }

    fn title(&self) -> &str {
        PAGE_TITLE
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        if let TouchEvent::Press(point) = event
            && self.look.header_zone().contains(point.to_point())
        {
            return Some(Action::GoBack);
        }
        match self.list.handle_touch(event) {
            ListGesture::None => None,
            ListGesture::Scrolled => {
                self.dirty = true;
                None
            }
            ListGesture::Tapped(index) => ENTRIES
                .get(index)
                .map(|entry| Action::NavigateToPage(entry.target)),
        }
    }

    fn update(&mut self) {}

    fn on_event(&mut self, event: &PageEvent) -> bool {
        let PageEvent::Wifi(state) = event else {
            return false;
        };
        let summary = Some(wifi_summary(state));
        if summary == self.wifi_summary {
            return false;
        }
        self.wifi_summary = summary;
        self.dirty = true;
        true
    }

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        self.draw_rows(display);
        draw_header(display, &self.look, PAGE_TITLE, true);
        draw_scroll_indicator(display, &self.look, &self.list);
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
    use crate::ui::core::TouchPoint;
    use crate::wifi::NetworkName;
    use embedded_graphics::prelude::*;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

    fn at(point: Point) -> TouchPoint {
        TouchPoint::new(point.x as u16, point.y as u16)
    }

    fn tap(page: &mut SettingsPage, point: Point) -> Option<Action> {
        page.handle_touch(TouchEvent::Press(at(point)))
            .or_else(|| page.handle_touch(TouchEvent::Release(at(point))))
    }

    fn row_center(page: &SettingsPage, index: usize) -> Point {
        let row = page.list.row_bounds(index, &page.look.profile, 0);
        let viewport = page.list.viewport();
        let top = row.top_left.y.max(viewport.top_left.y);
        let bottom = (row.top_left.y + row.size.height as i32)
            .min(viewport.top_left.y + viewport.size.height as i32);
        Point::new(page.look.profile.center().x, (top + bottom) / 2)
    }

    #[test]
    fn tapping_a_row_opens_its_panel() {
        for profile in PROFILES {
            let mut page = SettingsPage::new(profile);
            let first = row_center(&page, 0);
            assert_eq!(
                tap(&mut page, first),
                Some(Action::NavigateToPage(PageId::Wifi)),
                "{profile:?}"
            );
        }
    }

    #[test]
    fn the_last_row_is_reached_by_scrolling() {
        let mut page = SettingsPage::new(DisplayProfile::ROUND_466);
        assert!(page.list.is_scrollable(), "more rows than the glass holds");
        let start = row_center(&page, 1);
        let end = Point::new(start.x, start.y - 300);
        page.handle_touch(TouchEvent::Press(at(start)));
        assert_eq!(page.handle_touch(TouchEvent::Drag(at(end))), None);
        assert!(page.is_dirty());
        page.handle_touch(TouchEvent::Release(at(end)));
        assert_eq!(page.list.offset_px(), page.list.max_offset_px());

        let last = ENTRIES.len() - 1;
        let center = row_center(&page, last);
        assert_eq!(
            tap(&mut page, center),
            Some(Action::NavigateToPage(PageId::TestPattern))
        );
    }

    #[test]
    fn a_press_on_a_row_changes_nothing_on_screen() {
        let mut page = SettingsPage::new(DisplayProfile::ROUND_466);
        page.mark_clean();
        let first = row_center(&page, 0);
        assert_eq!(page.handle_touch(TouchEvent::Press(at(first))), None);
        assert!(!page.is_dirty());
    }

    #[test]
    fn pressing_the_header_goes_back() {
        let mut page = SettingsPage::new(DisplayProfile::ROUND_466);
        let header = page.look.header_center();
        assert_eq!(
            page.handle_touch(TouchEvent::Press(at(header))),
            Some(Action::GoBack)
        );
    }

    #[test]
    fn the_wifi_row_shows_the_link() {
        let mut page = SettingsPage::new(DisplayProfile::ROUND_466);
        let name = NetworkName::from_text("Greenhouse").expect("fits");
        let state = WifiState {
            link: LinkState::Connected { name, ipv4: None },
            ..WifiState::new()
        };
        assert!(page.on_event(&PageEvent::Wifi(alloc::boxed::Box::new(state.clone()))));
        assert_eq!(page.subtitle(&ENTRIES[0]), Some("Greenhouse"));
        assert!(!page.on_event(&PageEvent::Wifi(alloc::boxed::Box::new(state))));
    }
}
