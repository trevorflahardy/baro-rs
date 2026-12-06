//! Text of a panic, in the form that is kept across the reboot it causes.
//!
//! The firmware keeps the bytes in memory that survives a software reset.
//! That memory holds whatever was last written to it, including the remains
//! of an interrupted write or of an older firmware, so a record counts only
//! when its marker, length and every byte check out.

use core::fmt;

use heapless::String;

/// Longest panic text kept: enough for a source location and a sentence.
pub const PANIC_MESSAGE_CAPACITY: usize = 192;

/// Marks a complete record. Written last, cleared first.
pub const PANIC_RECORD_MAGIC: u32 = 0xBA20_DEAD;

/// A panic message read back after the reboot.
pub type PanicMessage = String<PANIC_MESSAGE_CAPACITY>;

const FIRST_PRINTABLE_ASCII: u8 = b' ';
const LAST_PRINTABLE_ASCII: u8 = b'~';
/// Stands in for a character the record cannot hold.
const REPLACEMENT: u8 = b'?';

const fn is_printable(byte: u8) -> bool {
    byte >= FIRST_PRINTABLE_ASCII && byte <= LAST_PRINTABLE_ASCII
}

/// Buffer a panic handler formats into: no heap, never fails, keeps what
/// fits. Holds printable ASCII only, so any prefix of it is valid text.
pub struct PanicText {
    bytes: [u8; PANIC_MESSAGE_CAPACITY],
    len: usize,
}

impl Default for PanicText {
    fn default() -> Self {
        Self::new()
    }
}

impl PanicText {
    pub const fn new() -> Self {
        Self {
            bytes: [0; PANIC_MESSAGE_CAPACITY],
            len: 0,
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    pub fn as_str(&self) -> &str {
        // Only printable ASCII is ever stored.
        core::str::from_utf8(self.as_bytes()).unwrap_or_default()
    }

    fn push(&mut self, byte: u8) {
        if let Some(slot) = self.bytes.get_mut(self.len) {
            *slot = byte;
            self.len += 1;
        }
    }
}

impl fmt::Write for PanicText {
    /// Line breaks and tabs become spaces; anything else outside printable
    /// ASCII becomes `?`. Text beyond the capacity is dropped.
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for ch in text.chars() {
            let byte = match u8::try_from(ch) {
                Ok(byte) if is_printable(byte) => byte,
                Ok(byte) if byte.is_ascii_whitespace() => b' ',
                _ => REPLACEMENT,
            };
            self.push(byte);
        }
        Ok(())
    }
}

/// Read a stored record back.
///
/// `None` unless `magic` marks a complete record with a plausible length.
/// Bytes that are not printable ASCII read as `?`.
pub fn decode(magic: u32, len: u32, bytes: impl IntoIterator<Item = u8>) -> Option<PanicMessage> {
    let len = usize::try_from(len).ok()?;
    if magic != PANIC_RECORD_MAGIC || len == 0 || len > PANIC_MESSAGE_CAPACITY {
        return None;
    }
    let mut message = PanicMessage::new();
    for byte in bytes.into_iter().take(len) {
        let byte = if is_printable(byte) {
            byte
        } else {
            REPLACEMENT
        };
        // `len` is at most the capacity, so every push fits.
        let _ = message.push(char::from(byte));
    }
    Some(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::fmt::Write;

    #[test]
    fn a_stored_message_reads_back() {
        let mut text = PanicText::new();
        let _ = write!(text, "src/bin/main.rs:42: index out of bounds");
        let stored = text.as_bytes();
        let message = decode(
            PANIC_RECORD_MAGIC,
            stored.len() as u32,
            stored.iter().copied(),
        );
        assert_eq!(
            message.as_deref(),
            Some("src/bin/main.rs:42: index out of bounds")
        );
    }

    #[test]
    fn line_breaks_and_foreign_characters_are_flattened() {
        let mut text = PanicText::new();
        let _ = write!(text, "a\nb\tc 21°C");
        assert_eq!(text.as_str(), "a b c 21?C");
    }

    #[test]
    fn text_beyond_the_capacity_is_dropped() {
        let mut text = PanicText::new();
        for _ in 0..PANIC_MESSAGE_CAPACITY {
            let _ = text.write_str("xy");
        }
        assert_eq!(text.as_bytes().len(), PANIC_MESSAGE_CAPACITY);
    }

    #[test]
    fn memory_without_a_complete_record_is_not_a_message() {
        let garbage = [0xFF_u8; PANIC_MESSAGE_CAPACITY];
        assert_eq!(decode(0, 10, garbage), None);
        assert_eq!(decode(0xFFFF_FFFF, 10, garbage), None);
        assert_eq!(decode(PANIC_RECORD_MAGIC, 0, garbage), None);
        assert_eq!(decode(PANIC_RECORD_MAGIC, u32::MAX, garbage), None);
    }

    #[test]
    fn corrupt_bytes_in_a_marked_record_read_as_question_marks() {
        let bytes = [b'o', 0x00, 0xC3, b'k'];
        let message = decode(PANIC_RECORD_MAGIC, bytes.len() as u32, bytes);
        assert_eq!(message.as_deref(), Some("o??k"));
    }
}
