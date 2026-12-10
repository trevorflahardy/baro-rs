//! The password keyboard: type a network's password and join it.
//!
//! Under the header (the network's name; touching it cancels) is the field
//! with what has been typed, hidden behind asterisks until the field is
//! touched, then a line on what happens next, then the keys. See
//! [`crate::ui::keyboard`] for the layers and why the keys are smaller than
//! a touch target.
//!
//! Keys act on press, as soon as the finger lands, which suits typing; the
//! display manager then drops the rest of that touch. Join sends the
//! network and password to the radio and waits here: a join that works
//! leaves for the Wi-Fi panel, one that fails says why and keeps what was
//! typed so it can be corrected.

extern crate alloc;
use alloc::string::String;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::display_profile::DisplayProfile;
use crate::pages::page::Page;
use crate::ui::core::{Action, PageEvent, PageId, TouchEvent};
use crate::ui::gfx::{
    CENTERED, Canvas, Font, LEFT_MIDDLE, RIGHT_MIDDLE, fill_rounded_rect, stroke_line,
};
use crate::ui::keyboard::{KEY_SLOTS, Key, KeyGrid, KeyLayer, key_in_slot};
use crate::ui::kit::{Look, TOUCH_TARGET_REF_PX, draw_header};
use crate::ui::list::{ELLIPSIS, fit_text};
use crate::ui::styling::{
    COLOR_BACKGROUND, COLOR_BAD_FOREGROUND, COLOR_FOREGROUND, COLOR_STROKE, GRAY, LIGHT_GRAY, WHITE,
};
use crate::wifi::{Credentials, JoinFailure, LinkState, NetworkName, Passphrase, WifiState};

/// The field with the typed text.
const FIELD_HEIGHT_REF_PX: u32 = 52;
const FIELD_TOP_GAP_REF_PX: u32 = 4;
const FIELD_SIDE_MARGIN_REF_PX: u32 = 40;
const FIELD_INSET_REF_PX: u32 = 26;
/// The line under the field.
const STATUS_HEIGHT_REF_PX: u32 = 30;
/// Keys: the space between them and between them and the glass's edge.
const KEY_GAP_REF_PX: u32 = 4;
const KEY_EDGE_MARGIN_REF_PX: u32 = 4;
/// Space left below the last row of keys.
const KEYS_BOTTOM_MARGIN_REF_PX: u32 = 4;
/// Corner radius of a key, as a share of its side.
const KEY_CORNER_DIVISOR: u32 = 4;
/// The space bar's mark, as shares of the key's side.
const SPACE_MARK_WIDTH_DIVISOR: i32 = 2;
const SPACE_MARK_HEIGHT_DIVISOR: i32 = 6;

/// Room the header keeps for its back chevron, in cap heights, and its
/// distance from the glass's edge.
const HEADER_CHEVRON_CAPS: u32 = 2;
const HEADER_SIDE_MARGIN_REF_PX: u32 = 8;

const MASK: &str = "*";
const PLACEHOLDER: &str = "Password";
const SHOW_LABEL: &str = "Show";
const HIDE_LABEL: &str = "Hide";
const BACKSPACE_LABEL: &str = "Del";
const JOIN_LABEL: &str = "Join";

/// What the line under the field says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    /// Nothing sent yet: how long the password must be.
    Typing,
    Joining,
    Failed(JoinFailure),
}

/// The password keyboard for one network.
pub struct PasswordPage {
    look: Look,
    name: NetworkName,
    passphrase: Passphrase,
    layer: KeyLayer,
    reveal: bool,
    grid: KeyGrid,
    field: Rectangle,
    status_center: Point,
    /// The slot pressed last, drawn lit.
    pressed: Option<usize>,
    status: Status,
    /// Join attempts the radio had started when the state was last seen.
    seen_attempts: u32,
    /// The attempts count when Join was pressed; the outcome is the first
    /// state from a later attempt.
    awaiting: Option<u32>,
    /// The join worked: leave for the Wi-Fi panel.
    joined: bool,
    dirty: bool,
}

impl PasswordPage {
    pub fn new(profile: DisplayProfile, name: NetworkName) -> Self {
        let look = Look::new(profile);
        let field = field_bounds(&look);
        let status_top = field.top_left.y + field.size.height as i32;
        let status_height = look.px(STATUS_HEIGHT_REF_PX);
        let status_center = Point::new(profile.center().x, status_top + status_height as i32 / 2);
        let keys_top = status_top + status_height as i32;
        let keys_bottom =
            i32::from(profile.height_px()) - look.px(KEYS_BOTTOM_MARGIN_REF_PX) as i32;
        let keys_area = Rectangle::new(
            Point::new(0, keys_top),
            Size::new(
                u32::from(profile.width_px()),
                (keys_bottom - keys_top).max(0) as u32,
            ),
        );
        let grid = KeyGrid::fit(
            &profile,
            keys_area,
            look.px(KEY_GAP_REF_PX),
            look.px(KEY_EDGE_MARGIN_REF_PX),
            KEY_SLOTS,
            look.px(TOUCH_TARGET_REF_PX),
        );
        Self {
            look,
            name,
            passphrase: Passphrase::new(),
            layer: KeyLayer::Lower,
            reveal: false,
            grid,
            field,
            status_center,
            pressed: None,
            status: Status::Typing,
            seen_attempts: 0,
            awaiting: None,
            joined: false,
            dirty: true,
        }
    }

    /// Side of every key.
    pub fn key_px(&self) -> u32 {
        self.grid.key_px()
    }

    pub fn layer(&self) -> KeyLayer {
        self.layer
    }

    /// Where `key` is on the layer shown, if it is on it.
    pub fn key_center(&self, key: Key) -> Option<Point> {
        (0..self.grid.slot_count())
            .find(|slot| self.key_at_slot(*slot) == Some(key))
            .and_then(|slot| self.grid.slot(slot))
            .map(|slot| slot.center())
    }

    /// Middle of the field; touching it shows or hides the password.
    pub fn field_center(&self) -> Point {
        self.field.center()
    }

    fn key_at_slot(&self, slot: usize) -> Option<Key> {
        key_in_slot(self.layer, slot, self.grid.slot_count())
    }

    fn can_join(&self) -> bool {
        self.passphrase.is_long_enough() && self.awaiting.is_none()
    }

    /// Act on a key; `Some` when it asks the radio to join.
    fn press_key(&mut self, key: Key) -> Option<Action> {
        match key {
            Key::Char(ch) => {
                self.passphrase.push(ch);
                self.after_edit();
            }
            Key::Backspace => {
                self.passphrase.pop();
                self.after_edit();
            }
            Key::Shift => self.layer = self.layer.shifted(),
            Key::Switch => self.layer = self.layer.switched(),
            Key::Join if self.can_join() => {
                self.awaiting = Some(self.seen_attempts);
                self.status = Status::Joining;
                return Some(Action::JoinNetwork(Credentials {
                    name: self.name,
                    passphrase: self.passphrase,
                }));
            }
            Key::Join => {}
        }
        None
    }

    /// A failure stays up only until the password is changed.
    fn after_edit(&mut self) {
        if matches!(self.status, Status::Failed(_)) {
            self.status = Status::Typing;
        }
    }

    /// Follow the radio: once an attempt started after Join was pressed
    /// has an outcome for this network, show it.
    fn take_state(&mut self, state: &WifiState) -> bool {
        self.seen_attempts = state.join_attempts;
        let Some(asked_at) = self.awaiting else {
            return false;
        };
        if state.join_attempts <= asked_at || state.link.network() != Some(&self.name) {
            return false;
        }
        match state.link {
            LinkState::Connected { .. } => {
                self.awaiting = None;
                self.joined = true;
            }
            LinkState::Failed { reason, .. } => {
                self.awaiting = None;
                self.status = Status::Failed(reason);
            }
            LinkState::Joining(_) | LinkState::Idle => return false,
        }
        self.dirty = true;
        true
    }

    fn status_line(&self) -> (&'static str, Rgb565) {
        match self.status {
            Status::Joining => ("Joining...", LIGHT_GRAY),
            Status::Failed(reason) => (reason.label(), COLOR_BAD_FOREGROUND),
            Status::Typing if self.passphrase.is_long_enough() => ("Ready to join", LIGHT_GRAY),
            Status::Typing => ("8 to 63 characters", LIGHT_GRAY),
        }
    }

    fn draw_field<C: Canvas>(&self, canvas: &mut C) {
        let field = self.field;
        fill_rounded_rect(canvas, field, field.size.height / 2, COLOR_FOREGROUND);
        let inset = self.look.px(FIELD_INSET_REF_PX) as i32;
        let center_y = field.center().y;
        let caption = self.look.type_scale.caption;
        let toggle = if self.reveal { HIDE_LABEL } else { SHOW_LABEL };
        let right = field.top_left.x + field.size.width as i32 - inset;
        caption.draw(
            canvas,
            toggle,
            Point::new(right, center_y),
            RIGHT_MIDDLE,
            LIGHT_GRAY,
        );

        let left = Point::new(field.top_left.x + inset, center_y);
        let text_right = right - caption.text_width(toggle) as i32 - inset;
        let room = (text_right - left.x).max(0) as u32;
        let font = self.look.type_scale.body;
        if self.passphrase.is_empty() {
            font.draw(canvas, PLACEHOLDER, left, LEFT_MIDDLE, GRAY);
            return;
        }
        let mut masked = String::new();
        let shown = if self.reveal {
            self.passphrase.expose()
        } else {
            masked.extend(core::iter::repeat_n(MASK, self.passphrase.len()));
            masked.as_str()
        };
        font.draw(
            canvas,
            tail_that_fits(font, shown, room),
            left,
            LEFT_MIDDLE,
            WHITE,
        );
    }

    fn draw_keys<C: Canvas>(&self, canvas: &mut C) {
        for slot in 0..self.grid.slot_count() {
            let (Some(key), Some(bounds)) = (self.key_at_slot(slot), self.grid.slot(slot)) else {
                continue;
            };
            self.draw_key(canvas, key, bounds, self.pressed == Some(slot));
        }
    }

    fn draw_key<C: Canvas>(&self, canvas: &mut C, key: Key, bounds: Rectangle, lit: bool) {
        let (fill, text_color) = match key {
            _ if lit => (GRAY, WHITE),
            Key::Join if self.can_join() => (WHITE, COLOR_BACKGROUND),
            Key::Join => (COLOR_FOREGROUND, GRAY),
            Key::Char(_) => (COLOR_FOREGROUND, WHITE),
            Key::Shift | Key::Switch | Key::Backspace => (COLOR_STROKE, WHITE),
        };
        fill_rounded_rect(canvas, bounds, bounds.size.width / KEY_CORNER_DIVISOR, fill);
        let center = bounds.center();
        let type_scale = self.look.type_scale;
        let mut encoded = [0; 4];
        let (label, font): (&str, &Font) = match key {
            Key::Char(' ') => {
                draw_space_mark(canvas, &self.look, bounds, text_color);
                return;
            }
            Key::Char(ch) => (ch.encode_utf8(&mut encoded), type_scale.body),
            Key::Shift => (self.layer.shift_label(), type_scale.caption),
            Key::Switch => (self.layer.switch_label(), type_scale.caption),
            Key::Backspace => (BACKSPACE_LABEL, type_scale.caption),
            Key::Join => (JOIN_LABEL, type_scale.caption),
        };
        font.draw(canvas, label, center, CENTERED, text_color);
    }
}

/// `name` as the header shows it: cut short with an ellipsis when it is
/// wider than the glass leaves room for beside the back chevron.
fn header_title(look: &Look, name: &str) -> String {
    let font = look.type_scale.title;
    let cap = font.cap_height_px.max(0) as u32;
    let band = look.profile.safe_band(
        look.header_center().y - cap as i32 / 2,
        cap,
        look.px(HEADER_SIDE_MARGIN_REF_PX),
    );
    let chevron_room = HEADER_CHEVRON_CAPS * cap;
    let room = band.size.width.saturating_sub(chevron_room);
    let (shown, cut) = fit_text(font, name, room);
    let mut title = String::from(shown);
    if cut {
        title.push_str(ELLIPSIS);
    }
    title
}

/// The field: under the header, as wide as the glass allows there.
fn field_bounds(look: &Look) -> Rectangle {
    let top = look.content_top() + look.px(FIELD_TOP_GAP_REF_PX) as i32;
    let height = look.px(FIELD_HEIGHT_REF_PX);
    look.profile
        .safe_band(top, height, look.px(FIELD_SIDE_MARGIN_REF_PX))
}

/// The end of `text` that fits `width_px`: the last characters typed stay
/// in view.
fn tail_that_fits<'a>(font: &Font, text: &'a str, width_px: u32) -> &'a str {
    let mut used = 0;
    let mut start = text.len();
    for (index, ch) in text.char_indices().rev() {
        let advance = font.text_width(ch.encode_utf8(&mut [0; 4]));
        if used + advance > width_px {
            break;
        }
        used += advance;
        start = index;
    }
    &text[start..]
}

/// The open box that marks the space bar.
fn draw_space_mark<C: Canvas>(canvas: &mut C, look: &Look, bounds: Rectangle, color: Rgb565) {
    let center = bounds.center();
    let side = bounds.size.width as i32;
    let half_width = side / SPACE_MARK_WIDTH_DIVISOR / 2;
    let height = side / SPACE_MARK_HEIGHT_DIVISOR;
    let stroke = look.icon_stroke();
    let bottom = center.y + height / 2;
    let left = Point::new(center.x - half_width, bottom);
    let right = Point::new(center.x + half_width, bottom);
    stroke_line(canvas, left, right, stroke, color);
    stroke_line(canvas, left, left - Point::new(0, height), stroke, color);
    stroke_line(canvas, right, right - Point::new(0, height), stroke, color);
}

impl Page for PasswordPage {
    fn id(&self) -> PageId {
        PageId::WifiPassword(self.name)
    }

    fn title(&self) -> &str {
        self.name.as_str()
    }

    fn on_activate(&mut self) {
        self.dirty = true;
    }

    fn handle_touch(&mut self, event: TouchEvent) -> Option<Action> {
        let TouchEvent::Press(point) = event else {
            return None;
        };
        let point = point.to_point();
        if self.look.header_zone().contains(point) {
            return Some(Action::GoBack);
        }
        if self.field.contains(point) {
            self.reveal = !self.reveal;
            self.dirty = true;
            return None;
        }
        let slot = self.grid.slot_at(point)?;
        let key = self.key_at_slot(slot)?;
        self.pressed = Some(slot);
        self.dirty = true;
        self.press_key(key)
    }

    fn update(&mut self) {}

    fn on_event(&mut self, event: &PageEvent) -> bool {
        match event {
            PageEvent::Wifi(state) => self.take_state(state),
            _ => false,
        }
    }

    fn take_action(&mut self) -> Option<Action> {
        core::mem::take(&mut self.joined).then_some(Action::NavigateToPage(PageId::Wifi))
    }

    fn draw_page<D: Canvas>(&mut self, display: &mut D) -> Result<(), D::Error> {
        display.clear(COLOR_BACKGROUND)?;
        let title = header_title(&self.look, self.name.as_str());
        draw_header(display, &self.look, &title, true);
        self.draw_field(display);
        let (status, color) = self.status_line();
        let caption = self.look.type_scale.caption;
        caption.draw(display, status, self.status_center, CENTERED, color);
        self.draw_keys(display);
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

    use super::*;
    use crate::ui::core::TouchPoint;
    use crate::ui::styling::TypeScale;
    use crate::wifi::PASSPHRASE_MAX_CHARS;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

    /// Smallest key the layout gives on the 466 px panel. The touch target
    /// rule cannot be met by a keyboard (see `ui::keyboard`).
    const MIN_KEY_ON_AMOLED_PX: u32 = 48;

    fn name() -> NetworkName {
        NetworkName::from_text("Greenhouse").expect("fits")
    }

    fn press(page: &mut PasswordPage, point: Point) -> Option<Action> {
        let at = TouchPoint::new(point.x as u16, point.y as u16);
        page.handle_touch(TouchEvent::Press(at))
    }

    fn press_key(page: &mut PasswordPage, key: Key) -> Option<Action> {
        let center = page.key_center(key).expect("key on this layer");
        press(page, center)
    }

    /// Type `text`, switching layers as a person would.
    fn type_text(page: &mut PasswordPage, text: &str) {
        for ch in text.chars() {
            let layer = KeyLayer::ALL
                .into_iter()
                .find(|layer| layer.chars().contains(ch))
                .expect("printable ASCII");
            while page.layer() != layer {
                let letters = |layer: KeyLayer| matches!(layer, KeyLayer::Lower | KeyLayer::Upper);
                let key = if letters(layer) == letters(page.layer()) {
                    Key::Shift
                } else {
                    Key::Switch
                };
                press_key(page, key);
            }
            press_key(page, Key::Char(ch));
        }
    }

    fn state(link: LinkState, join_attempts: u32) -> PageEvent {
        PageEvent::Wifi(Box::new(WifiState {
            link,
            join_attempts,
            ..WifiState::new()
        }))
    }

    #[test]
    fn every_printable_character_can_be_typed() {
        let printable: String = (' '..='~').collect();
        let (first, rest) = printable.split_at(PASSPHRASE_MAX_CHARS);
        for profile in PROFILES {
            for text in [first, rest] {
                let mut page = PasswordPage::new(profile, name());
                type_text(&mut page, text);
                assert_eq!(page.passphrase.expose(), text, "{profile:?}");
            }
        }
    }

    #[test]
    fn backspace_removes_the_last_character() {
        let mut page = PasswordPage::new(DisplayProfile::ROUND_466, name());
        type_text(&mut page, "ab");
        press_key(&mut page, Key::Backspace);
        assert_eq!(page.passphrase.expose(), "a");
        press_key(&mut page, Key::Backspace);
        press_key(&mut page, Key::Backspace);
        assert!(page.passphrase.is_empty());
    }

    #[test]
    fn typing_stops_at_the_longest_password() {
        let mut page = PasswordPage::new(DisplayProfile::ROUND_466, name());
        for _ in 0..PASSPHRASE_MAX_CHARS + 5 {
            press_key(&mut page, Key::Char('a'));
        }
        assert_eq!(page.passphrase.len(), PASSPHRASE_MAX_CHARS);
    }

    #[test]
    fn join_waits_for_a_long_enough_password() {
        let mut page = PasswordPage::new(DisplayProfile::ROUND_466, name());
        type_text(&mut page, "short");
        assert_eq!(press_key(&mut page, Key::Join), None);
        type_text(&mut page, "abc");
        let Some(Action::JoinNetwork(credentials)) = press_key(&mut page, Key::Join) else {
            panic!("eight characters are enough to join");
        };
        assert_eq!(credentials.name, name());
        assert_eq!(credentials.passphrase.expose(), "shortabc");
        assert_eq!(press_key(&mut page, Key::Join), None, "one join at a time");
    }

    #[test]
    fn a_wrong_password_comes_back_here_with_the_reason() {
        let mut page = PasswordPage::new(DisplayProfile::ROUND_466, name());
        page.on_event(&state(LinkState::Idle, 3));
        type_text(&mut page, "password1");
        press_key(&mut page, Key::Join);
        // A state from before the join was asked for changes nothing.
        let earlier = LinkState::Failed {
            name: name(),
            reason: JoinFailure::NotFound,
        };
        assert!(!page.on_event(&state(earlier, 3)));
        assert!(!page.on_event(&state(LinkState::Joining(name()), 4)));
        let failed = LinkState::Failed {
            name: name(),
            reason: JoinFailure::WrongPassword,
        };
        assert!(page.on_event(&state(failed, 4)));
        assert_eq!(page.status, Status::Failed(JoinFailure::WrongPassword));
        assert_eq!(page.take_action(), None, "stays for another try");
        assert_eq!(page.passphrase.expose(), "password1", "kept to correct");
        assert!(page.can_join());
    }

    #[test]
    fn a_join_that_works_leaves_for_the_wifi_panel() {
        let mut page = PasswordPage::new(DisplayProfile::ROUND_466, name());
        type_text(&mut page, "password1");
        press_key(&mut page, Key::Join);
        let connected = LinkState::Connected {
            name: name(),
            ipv4: None,
        };
        assert!(page.on_event(&state(connected, 1)));
        assert_eq!(
            page.take_action(),
            Some(Action::NavigateToPage(PageId::Wifi))
        );
        assert_eq!(page.take_action(), None);
    }

    #[test]
    fn touching_the_field_shows_and_hides_the_password() {
        let mut page = PasswordPage::new(DisplayProfile::ROUND_466, name());
        assert!(!page.reveal);
        let field = page.field_center();
        assert_eq!(press(&mut page, field), None);
        assert!(page.reveal);
        press(&mut page, field);
        assert!(!page.reveal);
    }

    #[test]
    fn the_header_cancels() {
        let mut page = PasswordPage::new(DisplayProfile::ROUND_466, name());
        let header = page.look.header_center();
        assert_eq!(press(&mut page, header), Some(Action::GoBack));
    }

    #[test]
    fn every_key_is_on_the_glass_below_the_field() {
        for profile in PROFILES {
            let page = PasswordPage::new(profile, name());
            assert_eq!(page.grid.slot_count(), KEY_SLOTS, "{profile:?}");
            let field_bottom = page.field.top_left.y + page.field.size.height as i32;
            for slot in 0..page.grid.slot_count() {
                let key = page.grid.slot(slot).expect("slot");
                assert!(key.top_left.y >= field_bottom, "{profile:?}");
                let corner = key.bottom_right().expect("not empty");
                assert!(profile.is_visible(key.top_left), "{profile:?}");
                assert!(profile.is_visible(corner), "{profile:?}");
            }
        }
    }

    #[test]
    fn amoled_keys_are_as_large_as_planned() {
        let page = PasswordPage::new(DisplayProfile::ROUND_466, name());
        assert!(page.key_px() >= MIN_KEY_ON_AMOLED_PX, "{}", page.key_px());
    }

    #[test]
    fn the_last_characters_typed_stay_in_view() {
        let font = TypeScale::LARGE.body;
        let text = "abcdefghijklmnopqrstuvwxyz";
        let width = font.text_width("wxyz");
        assert_eq!(tail_that_fits(font, text, width), "wxyz");
        assert_eq!(tail_that_fits(font, "ab", width), "ab");
    }

    #[test]
    fn a_long_name_is_cut_to_fit_the_header() {
        let look = Look::new(DisplayProfile::ROUND_466);
        let title = header_title(&look, "A network whose name is far too long");
        assert!(title.ends_with(ELLIPSIS));
        assert_eq!(header_title(&look, "Attic"), "Attic");
    }
}
