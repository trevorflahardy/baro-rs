//! The Wi-Fi panel: the state of the link, the networks in range and the
//! saved network, as one scrolling list.
//!
//! Rows, top to bottom: the link (not a button), "Scan for networks", one
//! row per network the last scan found, and "Forget network" when one is
//! saved. Tapping a secured network opens the password keyboard; an open
//! network is joined at once. The panel asks for a scan when it opens.

extern crate alloc;
use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::display_profile::DisplayProfile;
use crate::pages::page::Page;
use crate::ui::core::{Action, PageEvent, PageId, TouchEvent};
use crate::ui::gfx::{Canvas, Clip};
use crate::ui::kit::{Look, draw_header};
use crate::ui::list::{
    ListGesture, ROW_SIDE_MARGIN_REF_PX, RowText, ScrollList, Trailing, draw_row,
    draw_scroll_indicator, row_inset_px,
};
use crate::ui::styling::{COLOR_BACKGROUND, COLOR_FOREGROUND};
use crate::wifi::{
    Credentials, LinkState, NetworkName, Passphrase, ScanState, ScannedNetwork, WifiState,
};

use super::icons::{draw_network_marks, marks_width_px};

const PAGE_TITLE: &str = "Wi-Fi";

/// What one row of the panel is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    /// The state of the link; shows, does nothing when tapped.
    Link,
    Scan,
    /// A network from the last scan, by its place in the list.
    Network(usize),
    Forget,
}

/// The Wi-Fi settings panel.
pub struct WifiPage {
    look: Look,
    list: ScrollList,
    state: WifiState,
    rows: Vec<Row>,
    /// A scan is asked for once, when the panel opens.
    scan_on_open: bool,
    dirty: bool,
}

impl WifiPage {
    pub fn new(profile: DisplayProfile) -> Self {
        let look = Look::new(profile);
        let state = WifiState::new();
        let rows = rows_for(&state);
        Self {
            look,
            list: ScrollList::below_header(&look, rows.len()),
            state,
            rows,
            scan_on_open: true,
            dirty: true,
        }
    }

    /// The list of rows, for a caller that scrolls it.
    pub fn list(&self) -> &ScrollList {
        &self.list
    }

    /// Where the row of the network called `name` is on screen, if the last
    /// scan found it.
    pub fn network_row(&self, name: &str) -> Option<Rectangle> {
        let index = self.rows.iter().position(|row| match row {
            Row::Network(network) => self
                .state
                .networks
                .get(*network)
                .is_some_and(|found| found.name.as_str() == name),
            _ => false,
        })?;
        let margin = self.look.px(ROW_SIDE_MARGIN_REF_PX);
        Some(self.list.row_bounds(index, &self.look.profile, margin))
    }

    fn action_for(&self, row: Row) -> Option<Action> {
        match row {
            Row::Link => None,
            Row::Scan => Some(Action::ScanNetworks),
            Row::Forget => Some(Action::ForgetNetwork),
            Row::Network(index) => self.state.networks.get(index).map(join_or_ask),
        }
    }

    fn draw_rows<C: Canvas>(&self, canvas: &mut C) {
        let margin = self.look.px(ROW_SIDE_MARGIN_REF_PX);
        let mut clipped = Clip::new(canvas, self.list.viewport());
        for index in self.list.visible_rows() {
            let Some(row) = self.rows.get(index) else {
                continue;
            };
            let bounds = self.list.row_bounds(index, &self.look.profile, margin);
            self.draw_one_row(&mut clipped, *row, bounds);
        }
    }

    fn draw_one_row<C: Canvas>(&self, canvas: &mut C, row: Row, bounds: Rectangle) {
        let (title, subtitle) = row_text(&self.state, row);
        let text = RowText::new(&title, subtitle.as_deref());
        let (fill, trailing) = match row {
            Row::Link => (COLOR_BACKGROUND, Trailing::Nothing),
            Row::Scan | Row::Forget => (COLOR_FOREGROUND, Trailing::Nothing),
            Row::Network(_) => (
                COLOR_FOREGROUND,
                Trailing::Reserved {
                    width_px: marks_width_px(&self.look),
                },
            ),
        };
        draw_row(canvas, &self.look, bounds, fill, &text, trailing);
        if let Row::Network(index) = row
            && let Some(network) = self.state.networks.get(index)
        {
            self.draw_marks(canvas, bounds, network);
        }
    }

    fn draw_marks<C: Canvas>(&self, canvas: &mut C, bounds: Rectangle, network: &ScannedNetwork) {
        let right = bounds.top_left.x + bounds.size.width as i32 - row_inset_px(&self.look) as i32;
        let at = Point::new(right, bounds.center().y);
        draw_network_marks(
            canvas,
            &self.look,
            at,
            network.signal_bars(),
            network.secured,
        );
    }

    fn take_state(&mut self, state: &WifiState) -> bool {
        if *state == self.state {
            return false;
        }
        self.state = state.clone();
        self.rows = rows_for(&self.state);
        self.list.set_row_count(self.rows.len());
        self.dirty = true;
        true
    }
}

/// The rows the panel shows for `state`.
fn rows_for(state: &WifiState) -> Vec<Row> {
    let mut rows = Vec::with_capacity(state.networks.len() + 3);
    rows.push(Row::Link);
    rows.push(Row::Scan);
    rows.extend((0..state.networks.len()).map(Row::Network));
    if state.saved.is_some() {
        rows.push(Row::Forget);
    }
    rows
}

/// Tapping a network: ask for its password, or join it at once when it is
/// open.
fn join_or_ask(network: &ScannedNetwork) -> Action {
    if network.secured {
        Action::NavigateToPage(PageId::WifiPassword(network.name))
    } else {
        Action::JoinNetwork(Credentials {
            name: network.name,
            passphrase: Passphrase::new(),
        })
    }
}

/// Title and subtitle of a row.
fn row_text(state: &WifiState, row: Row) -> (String, Option<String>) {
    match row {
        Row::Link => link_text(state),
        Row::Scan => (
            String::from("Scan for networks"),
            Some(String::from(scan_text(state))),
        ),
        Row::Forget => (
            String::from("Forget network"),
            state.saved.map(|name| String::from(name.as_str())),
        ),
        Row::Network(index) => match state.networks.get(index) {
            Some(network) => (
                String::from(network.name.as_str()),
                Some(String::from(network_detail(state, network))),
            ),
            None => (String::new(), None),
        },
    }
}

fn link_text(state: &WifiState) -> (String, Option<String>) {
    let name = |name: &NetworkName| String::from(name.as_str());
    match &state.link {
        LinkState::Idle => (
            String::from("Not connected"),
            Some(String::from(match state.saved {
                Some(_) => "Saved network not in reach",
                None => "Pick a network below",
            })),
        ),
        LinkState::Joining(network) => (String::from("Joining..."), Some(name(network))),
        LinkState::Connected {
            name: network,
            ipv4,
        } => (
            name(network),
            Some(match ipv4 {
                Some([a, b, c, d]) => alloc::format!("Connected, {a}.{b}.{c}.{d}"),
                None => String::from("Connected, waiting for an address"),
            }),
        ),
        LinkState::Failed {
            name: network,
            reason,
        } => (String::from(reason.label()), Some(name(network))),
    }
}

fn scan_text(state: &WifiState) -> &'static str {
    match state.scan {
        ScanState::NotScanned => "Not scanned yet",
        ScanState::Scanning => "Scanning...",
        ScanState::Failed => "Scan failed, tap to retry",
        ScanState::Done if state.networks.is_empty() => "No networks found",
        ScanState::Done => "Tap to scan again",
    }
}

fn network_detail(state: &WifiState, network: &ScannedNetwork) -> &'static str {
    let current = state.link.network() == Some(&network.name);
    match (&state.link, current, network.secured) {
        (LinkState::Connected { .. }, true, _) => "Connected",
        (LinkState::Joining(_), true, _) => "Joining...",
        (_, _, true) => "Secured",
        (_, _, false) => "Open",
    }
}

impl Page for WifiPage {
    fn id(&self) -> PageId {
        PageId::Wifi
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
            ListGesture::Tapped(index) => {
                self.rows.get(index).and_then(|row| self.action_for(*row))
            }
        }
    }

    fn update(&mut self) {}

    fn on_event(&mut self, event: &PageEvent) -> bool {
        match event {
            PageEvent::Wifi(state) => self.take_state(state),
            _ => false,
        }
    }

    fn take_action(&mut self) -> Option<Action> {
        if !core::mem::take(&mut self.scan_on_open) || self.state.scan == ScanState::Scanning {
            return None;
        }
        Some(Action::ScanNetworks)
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
    use alloc::boxed::Box;
    use alloc::vec;

    use super::*;
    use crate::ui::core::TouchPoint;
    use crate::ui::list::TAP_SLOP_REF_PX;
    use crate::wifi::JoinFailure;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

    fn network(name: &str, signal_dbm: i8, secured: bool) -> ScannedNetwork {
        ScannedNetwork {
            name: NetworkName::from_text(name).expect("fits"),
            signal_dbm,
            secured,
        }
    }

    fn scanned() -> WifiState {
        WifiState {
            scan: ScanState::Done,
            networks: vec![
                network("Greenhouse", -48, true),
                network("Library Guest", -60, false),
                network("Attic", -71, true),
                network("Workshop", -80, true),
                network("Boathouse", -88, true),
            ],
            saved: NetworkName::from_text("Greenhouse"),
            ..WifiState::new()
        }
    }

    fn page_with(profile: DisplayProfile, state: WifiState) -> WifiPage {
        let mut page = WifiPage::new(profile);
        page.on_event(&PageEvent::Wifi(Box::new(state)));
        page
    }

    fn at(point: Point) -> TouchPoint {
        TouchPoint::new(point.x as u16, point.y as u16)
    }

    fn tap(page: &mut WifiPage, point: Point) -> Option<Action> {
        page.handle_touch(TouchEvent::Press(at(point)))
            .or_else(|| page.handle_touch(TouchEvent::Release(at(point))))
    }

    /// Drag the list up by `distance_px`.
    fn drag_up(page: &mut WifiPage, distance_px: i32) {
        let start = page.list.viewport().center();
        let end = Point::new(start.x, start.y - distance_px);
        page.handle_touch(TouchEvent::Press(at(start)));
        page.handle_touch(TouchEvent::Drag(at(end)));
        page.handle_touch(TouchEvent::Release(at(end)));
    }

    /// Scroll with drags until row `index` is at the top of the list, or
    /// the list is at its end.
    fn show_row(page: &mut WifiPage, index: usize) {
        const MOST_DRAGS: usize = 32;
        let target = (index as u32 * page.list.pitch_px()).min(page.list.max_offset_px());
        let longest = page.list.viewport().size.height / 2;
        for _ in 0..MOST_DRAGS {
            let left = target.saturating_sub(page.list.offset_px());
            if left == 0 {
                return;
            }
            // A drag shorter than the slop is not a scroll: overshoot and
            // let the list stop at its end instead.
            drag_up(page, left.clamp(TAP_SLOP_REF_PX + 1, longest) as i32);
        }
        panic!("row {index} never came into view");
    }

    /// Centre of the visible part of the row of `name`.
    fn network_point(page: &mut WifiPage, name: &str) -> Point {
        let index = page
            .rows
            .iter()
            .position(|row| match row {
                Row::Network(network) => page.state.networks[*network].name.as_str() == name,
                _ => false,
            })
            .expect("listed");
        show_row(page, index);
        let row = page.network_row(name).expect("listed");
        let viewport = page.list.viewport();
        let top = row.top_left.y.max(viewport.top_left.y);
        let bottom = (row.top_left.y + row.size.height as i32)
            .min(viewport.top_left.y + viewport.size.height as i32);
        Point::new(row.center().x, (top + bottom) / 2)
    }

    #[test]
    fn the_panel_asks_for_a_scan_once_when_it_opens() {
        let mut page = WifiPage::new(DisplayProfile::ROUND_466);
        assert_eq!(page.take_action(), Some(Action::ScanNetworks));
        assert_eq!(page.take_action(), None);
    }

    #[test]
    fn no_scan_is_asked_for_while_one_runs() {
        let state = WifiState {
            scan: ScanState::Scanning,
            ..WifiState::new()
        };
        let mut page = page_with(DisplayProfile::ROUND_466, state);
        assert_eq!(page.take_action(), None);
    }

    #[test]
    fn rows_follow_the_state() {
        assert_eq!(rows_for(&WifiState::new()), [Row::Link, Row::Scan]);
        let rows = rows_for(&scanned());
        assert_eq!(rows.len(), 2 + 5 + 1);
        assert_eq!(rows.last(), Some(&Row::Forget));
    }

    #[test]
    fn a_secured_network_asks_for_its_password_and_an_open_one_is_joined() {
        for profile in PROFILES {
            let mut page = page_with(profile, scanned());
            let secured = network_point(&mut page, "Greenhouse");
            let name = NetworkName::from_text("Greenhouse").expect("fits");
            assert_eq!(
                tap(&mut page, secured),
                Some(Action::NavigateToPage(PageId::WifiPassword(name))),
                "{profile:?}"
            );
        }
        let mut page = page_with(DisplayProfile::ROUND_466, scanned());
        let open = network_point(&mut page, "Library Guest");
        let Some(Action::JoinNetwork(credentials)) = tap(&mut page, open) else {
            panic!("an open network is joined");
        };
        assert_eq!(credentials.name.as_str(), "Library Guest");
        assert!(credentials.passphrase.is_empty());
    }

    #[test]
    fn the_list_scrolls_to_the_forget_row() {
        let mut page = page_with(DisplayProfile::ROUND_466, scanned());
        assert!(page.list.is_scrollable());
        let last = page.rows.len() - 1;
        show_row(&mut page, last);
        assert_eq!(page.list.offset_px(), page.list.max_offset_px());
        let row = page
            .list
            .row_bounds(last, &DisplayProfile::ROUND_466, 0)
            .center();
        assert_eq!(tap(&mut page, row), Some(Action::ForgetNetwork));
    }

    #[test]
    fn the_link_row_says_why_a_join_failed() {
        let state = WifiState {
            link: LinkState::Failed {
                name: NetworkName::from_text("Attic").expect("fits"),
                reason: JoinFailure::WrongPassword,
            },
            ..WifiState::new()
        };
        let (title, subtitle) = link_text(&state);
        assert_eq!(title, "Wrong password");
        assert_eq!(subtitle.as_deref(), Some("Attic"));
    }

    #[test]
    fn a_new_state_redraws_and_the_same_one_does_not() {
        let mut page = page_with(DisplayProfile::ROUND_466, scanned());
        page.mark_clean();
        assert!(!page.on_event(&PageEvent::Wifi(Box::new(scanned()))));
        let mut changed = scanned();
        changed.scan = ScanState::Scanning;
        assert!(page.on_event(&PageEvent::Wifi(Box::new(changed))));
        assert!(page.is_dirty());
    }
}
