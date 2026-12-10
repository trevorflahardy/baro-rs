//! Short pieces of text stored inline, so they can be copied around in
//! actions and commands without the heap: network names and passphrases.

use core::fmt;

/// Most bytes a network name (SSID) has.
pub const NETWORK_NAME_MAX_BYTES: usize = 32;

/// Most characters a WPA passphrase has.
pub const PASSPHRASE_MAX_CHARS: usize = 63;

/// Fewest characters a WPA passphrase has. The radio refuses a shorter one.
pub const PASSPHRASE_MIN_CHARS: usize = 8;

/// Up to `N` bytes of UTF-8 text, held in place.
///
/// The length is a byte, so `N` is at most 255.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct InlineText<const N: usize> {
    bytes: [u8; N],
    len: u8,
}

impl<const N: usize> Default for InlineText<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> InlineText<N> {
    /// Empty text.
    pub const fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }

    /// `text` whole, or `None` when it is longer than `N` bytes.
    pub fn from_text(text: &str) -> Option<Self> {
        let mut inline = Self::new();
        text.chars().all(|ch| inline.push(ch)).then_some(inline)
    }

    /// As much of `text` as fits, cut at a character boundary.
    pub fn truncated(text: &str) -> Self {
        let mut inline = Self::new();
        for ch in text.chars() {
            if !inline.push(ch) {
                break;
            }
        }
        inline
    }

    /// The text. Always valid UTF-8: only whole characters are stored.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or_default()
    }

    /// Length in bytes.
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Number of characters.
    pub fn char_count(&self) -> usize {
        self.as_str().chars().count()
    }

    /// Append `ch`; `false` when it does not fit, leaving the text as it was.
    pub fn push(&mut self, ch: char) -> bool {
        let mut encoded = [0; 4];
        let encoded = ch.encode_utf8(&mut encoded).as_bytes();
        let start = usize::from(self.len);
        let end = start + encoded.len();
        let Some(slot) = self.bytes.get_mut(start..end) else {
            return false;
        };
        let Ok(new_len) = u8::try_from(end) else {
            return false;
        };
        slot.copy_from_slice(encoded);
        self.len = new_len;
        true
    }

    /// Remove and return the last character.
    pub fn pop(&mut self) -> Option<char> {
        let last = self.as_str().chars().next_back()?;
        // A char is at most four bytes, so its length fits a byte.
        self.len -= last.len_utf8() as u8;
        Some(last)
    }
}

impl<const N: usize> fmt::Debug for InlineText<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

/// The name of a Wi-Fi network (its SSID).
pub type NetworkName = InlineText<NETWORK_NAME_MAX_BYTES>;

/// A Wi-Fi passphrase. Its `Debug` never shows it, so it cannot reach the
/// log through an action or a command that carries it.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Passphrase(InlineText<PASSPHRASE_MAX_CHARS>);

impl Passphrase {
    pub const fn new() -> Self {
        Self(InlineText::new())
    }

    /// `text` whole, or `None` when it is longer than a passphrase may be or
    /// is not printable ASCII.
    pub fn from_text(text: &str) -> Option<Self> {
        let mut passphrase = Self::new();
        text.chars()
            .all(|ch| passphrase.push(ch))
            .then_some(passphrase)
    }

    /// Append `ch`; `false` when it is not printable ASCII or the passphrase
    /// is full.
    pub fn push(&mut self, ch: char) -> bool {
        is_passphrase_char(ch) && self.0.push(ch)
    }

    pub fn pop(&mut self) -> Option<char> {
        self.0.pop()
    }

    /// The passphrase itself. Only the radio and the page that edits it may
    /// look at it.
    pub fn expose(&self) -> &str {
        self.0.as_str()
    }

    /// Number of characters typed.
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the radio accepts it for a secured network.
    pub const fn is_long_enough(&self) -> bool {
        self.len() >= PASSPHRASE_MIN_CHARS
    }

    pub const fn is_full(&self) -> bool {
        self.len() >= PASSPHRASE_MAX_CHARS
    }
}

impl fmt::Debug for Passphrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Passphrase(hidden)")
    }
}

/// Printable ASCII, the characters a WPA passphrase is made of.
pub const fn is_passphrase_char(ch: char) -> bool {
    ch.is_ascii_graphic() || ch == ' '
}

/// What it takes to join a network. An open network has an empty
/// passphrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Credentials {
    pub name: NetworkName,
    pub passphrase: Passphrase,
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::format;

    use super::*;

    #[test]
    fn text_round_trips_and_refuses_what_does_not_fit() {
        let name = NetworkName::from_text("Home Network").expect("fits");
        assert_eq!(name.as_str(), "Home Network");
        assert_eq!(name.len(), 12);
        let longest = "x".repeat(NETWORK_NAME_MAX_BYTES);
        assert!(NetworkName::from_text(&longest).is_some());
        assert!(NetworkName::from_text(&format!("{longest}y")).is_none());
    }

    #[test]
    fn truncation_never_splits_a_character() {
        let text = format!("{}é", "a".repeat(NETWORK_NAME_MAX_BYTES - 1));
        let name = NetworkName::truncated(&text);
        assert_eq!(name.len(), NETWORK_NAME_MAX_BYTES - 1);
        assert!(name.as_str().chars().all(|ch| ch == 'a'));
    }

    #[test]
    fn push_and_pop_edit_the_end() {
        let mut text = InlineText::<4>::new();
        assert!(text.push('a'));
        assert!(text.push('é'));
        assert!(!text.push('é'), "only one byte left");
        assert!(text.push('b'));
        assert_eq!(text.as_str(), "aéb");
        assert_eq!(text.pop(), Some('b'));
        assert_eq!(text.pop(), Some('é'));
        assert_eq!(text.as_str(), "a");
        assert_eq!(text.pop(), Some('a'));
        assert_eq!(text.pop(), None);
    }

    #[test]
    fn a_passphrase_takes_printable_ascii_up_to_its_limit() {
        let mut passphrase = Passphrase::new();
        assert!(!passphrase.push('é'));
        assert!(!passphrase.push('\n'));
        for _ in 0..PASSPHRASE_MAX_CHARS {
            assert!(passphrase.push('~'));
        }
        assert!(passphrase.is_full());
        assert!(!passphrase.push('a'));
        assert_eq!(passphrase.len(), PASSPHRASE_MAX_CHARS);
    }

    #[test]
    fn a_passphrase_is_long_enough_from_eight_characters() {
        let short = Passphrase::from_text("1234567").expect("fits");
        let enough = Passphrase::from_text("12345678").expect("fits");
        assert!(!short.is_long_enough());
        assert!(enough.is_long_enough());
    }

    #[test]
    fn a_passphrase_never_shows_in_debug_output() {
        let credentials = Credentials {
            name: NetworkName::from_text("Cafe").expect("fits"),
            passphrase: Passphrase::from_text("hunter22").expect("fits"),
        };
        let shown = format!("{credentials:?}");
        assert!(!shown.contains("hunter22"), "{shown}");
        assert!(shown.contains("Cafe"), "{shown}");
    }
}
