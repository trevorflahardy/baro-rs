//! Commands a host sends to a running device through its debug mailbox.
//!
//! The mailbox is a block of 32-bit words in the firmware's RAM that a debug
//! probe reads and writes. This module is its wire format: which word holds
//! what, the command and page codes, and how a command's words become a
//! typed [`DebugCommand`] or a [`Rejection`]. `scripts/device_ctl.py` holds
//! the same numbers; change both together.

use embedded_graphics::prelude::Point;

use crate::diagnostics::render_bench::MAX_BENCH_FRAMES;
use crate::display_profile::DisplayProfile;
use crate::sensors::SensorType;
use crate::ui::core::{PageId, TouchEvent, TouchPoint};

/// First word of the mailbox ("BARO"). A host refuses to write unless it
/// reads this back, so a mailbox address taken from the wrong ELF never
/// lands in memory that belongs to something else.
pub const MAILBOX_MAGIC: u32 = 0x4241_524F;

/// Number of words in the mailbox.
pub const MAILBOX_WORDS: usize = 9;

/// Word that holds [`MAILBOX_MAGIC`]; never written after boot.
pub const WORD_MAGIC: usize = 0;
/// Host-chosen, non-zero id of the request, echoed in [`WORD_ACK_ID`].
pub const WORD_REQUEST_ID: usize = 1;
/// First of the [`ARG_WORDS`] argument words.
pub const WORD_FIRST_ARG: usize = 2;
/// Command code. The host writes it after every other word, since it is
/// what the firmware waits for; the firmware sets it back to
/// [`COMMAND_NONE`] when it takes the command.
pub const WORD_COMMAND: usize = 6;
/// Id of the last request the firmware finished.
pub const WORD_ACK_ID: usize = 7;
/// Result of that request: [`RESULT_DONE`] or a [`Rejection::code`].
pub const WORD_RESULT: usize = 8;

/// Number of argument words a command carries.
pub const ARG_WORDS: usize = 4;

/// The command word while no command is waiting.
pub const COMMAND_NONE: u32 = 0;
/// Show a page; argument 0 is its page code.
pub const COMMAND_GO_TO: u32 = 1;
/// Tap at (argument 0, argument 1).
pub const COMMAND_TAP: u32 = 2;
/// Swipe from (argument 0, argument 1) to (argument 2, argument 3).
pub const COMMAND_SWIPE: u32 = 3;
/// Panic on purpose, to exercise the panic handler; takes no arguments.
pub const COMMAND_PANIC: u32 = 4;
/// Write the SD card's root directory into the data buffer, one
/// `<name> <bytes>` line per entry; takes no arguments.
pub const COMMAND_LIST_FILES: u32 = 5;
/// Copy a piece of a file in the SD card's root directory into the data
/// buffer. Arguments 0 to 2 hold the file's name as up to
/// [`FILE_NAME_BYTES`] ASCII bytes, first byte lowest, zero padded; argument
/// 3 is the byte offset to read from.
pub const COMMAND_READ_FILE: u32 = 6;

/// Draw the page on screen argument 0 times (1 to
/// [`MAX_BENCH_FRAMES`]), sending the whole frame each time, and write how
/// long each stage took into the data buffer as text.
pub const COMMAND_RENDER_BENCH: u32 = 7;
/// Write the timing of the frame last drawn into the data buffer as text;
/// takes no arguments.
pub const COMMAND_LAST_FRAME: u32 = 8;

/// Longest file name a command can carry: an 8.3 name with its dot.
pub const FILE_NAME_BYTES: usize = 12;

/// Size of the buffer the file commands answer in. The firmware publishes
/// it as `BARO_DEBUG_DATA`, with [`DATA_INFO_WORDS`] words beside it in
/// `BARO_DEBUG_DATA_INFO`.
pub const DATA_BYTES: usize = 2_048;
/// Number of words in the data buffer's information block.
pub const DATA_INFO_WORDS: usize = 2;
/// Word that holds how many bytes of the data buffer are valid.
pub const DATA_INFO_VALID_BYTES: usize = 0;
/// Word that holds the length of the whole file a piece was read from, or
/// of the whole listing.
pub const DATA_INFO_TOTAL_BYTES: usize = 1;

/// The command was carried out.
pub const RESULT_DONE: u32 = 1;
/// See [`Rejection::UnknownCommand`].
pub const RESULT_UNKNOWN_COMMAND: u32 = 2;
/// See [`Rejection::UnknownPage`].
pub const RESULT_UNKNOWN_PAGE: u32 = 3;
/// See [`Rejection::OutsidePanel`].
pub const RESULT_OUTSIDE_PANEL: u32 = 4;
/// See [`Rejection::BadFileName`].
pub const RESULT_BAD_FILE_NAME: u32 = 5;
/// See [`Rejection::NoCard`].
pub const RESULT_NO_CARD: u32 = 6;
/// See [`Rejection::FileError`].
pub const RESULT_FILE_ERROR: u32 = 7;
/// See [`Rejection::BadFrameCount`].
pub const RESULT_BAD_FRAME_COUNT: u32 = 8;

pub const PAGE_HOME: u32 = 0;
pub const PAGE_SETTINGS: u32 = 1;
pub const PAGE_DISPLAY_SETTINGS: u32 = 2;
pub const PAGE_DIAGNOSTICS: u32 = 3;
pub const PAGE_TEST_PATTERN: u32 = 4;
pub const PAGE_WIFI: u32 = 5;
/// A sensor's dial is this plus its position in [`SensorType::ALL`].
pub const PAGE_DIAL_BASE: u32 = 16;
/// A sensor's trend is this plus its position in [`SensorType::ALL`].
pub const PAGE_TREND_BASE: u32 = 32;

/// Drag events between the press and the release of a swipe. Few, because
/// the display manager may redraw the page for each one.
const SWIPE_DRAG_STEPS: u32 = 4;

/// Why the firmware did not carry out a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// The command code is not one of the `COMMAND_*` codes.
    UnknownCommand,
    /// The page code names no page.
    UnknownPage,
    /// A coordinate is off the panel, or under the bezel of a round one.
    OutsidePanel,
    /// The file name is empty or has a byte that is not printable ASCII.
    BadFileName,
    /// The device has no SD card to read.
    NoCard,
    /// The card could not be read, or has no file of that name.
    FileError,
    /// A benchmark draws 1 to [`MAX_BENCH_FRAMES`] frames.
    BadFrameCount,
}

impl Rejection {
    /// What the firmware stores in the result word.
    pub const fn code(self) -> u32 {
        match self {
            Self::UnknownCommand => RESULT_UNKNOWN_COMMAND,
            Self::UnknownPage => RESULT_UNKNOWN_PAGE,
            Self::OutsidePanel => RESULT_OUTSIDE_PANEL,
            Self::BadFileName => RESULT_BAD_FILE_NAME,
            Self::NoCard => RESULT_NO_CARD,
            Self::FileError => RESULT_FILE_ERROR,
            Self::BadFrameCount => RESULT_BAD_FRAME_COUNT,
        }
    }
}

/// A press at `from`, a move to `to` and a release there. A tap is a
/// gesture that does not move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gesture {
    pub from: TouchPoint,
    pub to: TouchPoint,
}

impl Gesture {
    /// The touch events a finger making this gesture produces, in order.
    pub fn events(self) -> impl Iterator<Item = TouchEvent> {
        let drag_steps = if self.from == self.to {
            0
        } else {
            SWIPE_DRAG_STEPS
        };
        let drags = (1..=drag_steps).map(move |step| TouchEvent::Drag(self.point_at(step)));
        core::iter::once(TouchEvent::Press(self.from))
            .chain(drags)
            .chain(core::iter::once(TouchEvent::Release(self.to)))
    }

    /// Where the finger is after `step` of [`SWIPE_DRAG_STEPS`] equal steps.
    fn point_at(self, step: u32) -> TouchPoint {
        let along = |from: u16, to: u16| {
            let travel = (i64::from(to) - i64::from(from)) * i64::from(step);
            let position = i64::from(from) + travel / i64::from(SWIPE_DRAG_STEPS);
            // Between two `u16` ends, so it fits.
            u16::try_from(position).unwrap_or(to)
        };
        TouchPoint::new(along(self.from.x, self.to.x), along(self.from.y, self.to.y))
    }
}

/// Name of a file in the SD card's root directory, as a command carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileName {
    bytes: [u8; FILE_NAME_BYTES],
    len: usize,
}

impl FileName {
    /// Unpack a name from argument words: first byte in the lowest byte of
    /// the first word, zero padded.
    fn from_words(words: [u32; FILE_NAME_BYTES / BYTES_PER_WORD]) -> Result<Self, Rejection> {
        let mut bytes = [0; FILE_NAME_BYTES];
        let (chunks, _) = bytes.as_chunks_mut::<BYTES_PER_WORD>();
        for (chunk, word) in chunks.iter_mut().zip(words) {
            *chunk = word.to_le_bytes();
        }
        let len = bytes
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(FILE_NAME_BYTES);
        let name = &bytes[..len];
        let padding = &bytes[len..];
        if name.is_empty()
            || !name.iter().all(u8::is_ascii_graphic)
            || padding.iter().any(|byte| *byte != 0)
        {
            return Err(Rejection::BadFileName);
        }
        Ok(Self { bytes, len })
    }

    /// The name as text.
    pub fn as_str(&self) -> &str {
        // Checked to be ASCII when the name was unpacked.
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or_default()
    }
}

/// Bytes in a mailbox word.
const BYTES_PER_WORD: usize = 4;

/// What a host asked the device to do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DebugCommand {
    /// Show a page, as if navigated to.
    GoTo(PageId),
    /// Touch the panel, as a finger would.
    Touch(Gesture),
    /// Panic on purpose, so the panic record, the reboot and the reset cause
    /// can be checked on hardware.
    Panic,
    /// List the SD card's root directory into the data buffer.
    ListFiles,
    /// Copy a piece of a file into the data buffer, from `offset` on.
    ReadFile { name: FileName, offset: u32 },
    /// Time the stages of drawing the page on screen, over `frames` frames.
    RenderBench { frames: u8 },
    /// Report the timing of the frame last drawn.
    LastFrame,
}

/// Turn a command code and its argument words into a command for a panel
/// described by `profile`.
pub fn decode(
    code: u32,
    args: [u32; ARG_WORDS],
    profile: &DisplayProfile,
) -> Result<DebugCommand, Rejection> {
    let [first, second, third, fourth] = args;
    match code {
        COMMAND_GO_TO => page_from_code(first)
            .map(DebugCommand::GoTo)
            .ok_or(Rejection::UnknownPage),
        COMMAND_TAP => {
            let at = panel_point(first, second, profile)?;
            Ok(DebugCommand::Touch(Gesture { from: at, to: at }))
        }
        COMMAND_SWIPE => {
            let from = panel_point(first, second, profile)?;
            let to = panel_point(third, fourth, profile)?;
            Ok(DebugCommand::Touch(Gesture { from, to }))
        }
        COMMAND_PANIC => Ok(DebugCommand::Panic),
        COMMAND_LIST_FILES => Ok(DebugCommand::ListFiles),
        COMMAND_READ_FILE => Ok(DebugCommand::ReadFile {
            name: FileName::from_words([first, second, third])?,
            offset: fourth,
        }),
        COMMAND_RENDER_BENCH => u8::try_from(first)
            .ok()
            .filter(|frames| (1..=MAX_BENCH_FRAMES).contains(&usize::from(*frames)))
            .map(|frames| DebugCommand::RenderBench { frames })
            .ok_or(Rejection::BadFrameCount),
        COMMAND_LAST_FRAME => Ok(DebugCommand::LastFrame),
        _ => Err(Rejection::UnknownCommand),
    }
}

fn page_from_code(code: u32) -> Option<PageId> {
    match code {
        PAGE_HOME => Some(PageId::Home),
        PAGE_SETTINGS => Some(PageId::Settings),
        PAGE_DISPLAY_SETTINGS => Some(PageId::DisplaySettings),
        PAGE_DIAGNOSTICS => Some(PageId::Diagnostics),
        PAGE_TEST_PATTERN => Some(PageId::TestPattern),
        PAGE_WIFI => Some(PageId::Wifi),
        PAGE_DIAL_BASE..PAGE_TREND_BASE => sensor_at(code - PAGE_DIAL_BASE).map(PageId::Dial),
        _ => sensor_at(code.checked_sub(PAGE_TREND_BASE)?).map(PageId::Trend),
    }
}

fn sensor_at(position: u32) -> Option<SensorType> {
    SensorType::ALL
        .get(usize::try_from(position).ok()?)
        .copied()
}

/// The point (x, y) if a finger could touch it on this panel.
fn panel_point(x: u32, y: u32, profile: &DisplayProfile) -> Result<TouchPoint, Rejection> {
    let x = u16::try_from(x).map_err(|_| Rejection::OutsidePanel)?;
    let y = u16::try_from(y).map_err(|_| Rejection::OutsidePanel)?;
    if profile.is_visible(Point::new(i32::from(x), i32::from(y))) {
        Ok(TouchPoint::new(x, y))
    } else {
        Err(Rejection::OutsidePanel)
    }
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec::Vec;

    use super::*;

    const ROUND: DisplayProfile = DisplayProfile::ROUND_466;
    const RECTANGULAR: DisplayProfile = DisplayProfile::rectangular(320, 240);
    const NO_ARGS: [u32; ARG_WORDS] = [0; ARG_WORDS];

    fn go_to(page_code: u32) -> Result<DebugCommand, Rejection> {
        decode(COMMAND_GO_TO, [page_code, 0, 0, 0], &ROUND)
    }

    #[test]
    fn mailbox_words_are_distinct_and_the_command_is_the_last_one_the_host_writes() {
        let host_words = WORD_REQUEST_ID..=WORD_COMMAND;
        assert_eq!(WORD_FIRST_ARG, WORD_REQUEST_ID + 1);
        assert_eq!(WORD_COMMAND, WORD_FIRST_ARG + ARG_WORDS);
        assert!(!host_words.contains(&WORD_MAGIC));
        assert!(!host_words.contains(&WORD_ACK_ID));
        assert!(!host_words.contains(&WORD_RESULT));
        assert_ne!(WORD_ACK_ID, WORD_RESULT);
        assert_eq!(MAILBOX_WORDS, WORD_RESULT + 1);
    }

    #[test]
    fn fixed_pages_decode() {
        let pages = [
            (PAGE_HOME, PageId::Home),
            (PAGE_SETTINGS, PageId::Settings),
            (PAGE_DISPLAY_SETTINGS, PageId::DisplaySettings),
            (PAGE_DIAGNOSTICS, PageId::Diagnostics),
            (PAGE_TEST_PATTERN, PageId::TestPattern),
            (PAGE_WIFI, PageId::Wifi),
        ];
        for (code, page) in pages {
            assert_eq!(go_to(code), Ok(DebugCommand::GoTo(page)));
        }
    }

    #[test]
    fn every_sensor_has_a_dial_and_a_trend_code() {
        for (position, sensor) in SensorType::ALL.iter().enumerate() {
            let position = position as u32;
            assert_eq!(
                go_to(PAGE_DIAL_BASE + position),
                Ok(DebugCommand::GoTo(PageId::Dial(*sensor)))
            );
            assert_eq!(
                go_to(PAGE_TREND_BASE + position),
                Ok(DebugCommand::GoTo(PageId::Trend(*sensor)))
            );
        }
    }

    #[test]
    fn dial_codes_do_not_run_into_trend_codes() {
        assert!(PAGE_DIAL_BASE + SensorType::ALL.len() as u32 <= PAGE_TREND_BASE);
    }

    #[test]
    fn page_codes_that_name_no_page_are_rejected() {
        let sensors = SensorType::ALL.len() as u32;
        let unknown = [
            PAGE_WIFI + 1,
            PAGE_DIAL_BASE - 1,
            PAGE_DIAL_BASE + sensors,
            PAGE_TREND_BASE - 1,
            PAGE_TREND_BASE + sensors,
            u32::MAX,
        ];
        for code in unknown {
            assert_eq!(go_to(code), Err(Rejection::UnknownPage), "page {code}");
        }
    }

    #[test]
    fn the_panic_command_takes_no_arguments() {
        assert_eq!(
            decode(COMMAND_PANIC, NO_ARGS, &ROUND),
            Ok(DebugCommand::Panic)
        );
    }

    #[test]
    fn a_benchmark_draws_one_to_the_most_frames() {
        let bench = |frames: u32| decode(COMMAND_RENDER_BENCH, [frames, 0, 0, 0], &ROUND);
        assert_eq!(bench(8), Ok(DebugCommand::RenderBench { frames: 8 }));
        assert_eq!(bench(0), Err(Rejection::BadFrameCount));
        assert_eq!(
            bench(MAX_BENCH_FRAMES as u32 + 1),
            Err(Rejection::BadFrameCount)
        );
        assert_eq!(
            decode(COMMAND_LAST_FRAME, NO_ARGS, &ROUND),
            Ok(DebugCommand::LastFrame)
        );
    }

    /// Pack a name the way the host script does.
    fn name_words(name: &[u8]) -> [u32; ARG_WORDS] {
        let mut bytes = [0; FILE_NAME_BYTES];
        bytes[..name.len()].copy_from_slice(name);
        let word = |index: usize| {
            u32::from_le_bytes([
                bytes[index * BYTES_PER_WORD],
                bytes[index * BYTES_PER_WORD + 1],
                bytes[index * BYTES_PER_WORD + 2],
                bytes[index * BYTES_PER_WORD + 3],
            ])
        };
        [word(0), word(1), word(2), 0]
    }

    #[test]
    fn a_file_read_carries_its_name_and_offset() {
        let mut args = name_words(b"roll_5m.bin");
        args[3] = 4_096;
        let Ok(DebugCommand::ReadFile { name, offset }) = decode(COMMAND_READ_FILE, args, &ROUND)
        else {
            panic!("a valid read was rejected");
        };
        assert_eq!(name.as_str(), "roll_5m.bin");
        assert_eq!(offset, 4_096);
    }

    #[test]
    fn a_name_of_the_full_length_is_kept_whole() {
        let args = name_words(b"lifetime.bin");
        let Ok(DebugCommand::ReadFile { name, .. }) = decode(COMMAND_READ_FILE, args, &ROUND)
        else {
            panic!("a valid read was rejected");
        };
        assert_eq!(name.as_str(), "lifetime.bin");
    }

    #[test]
    fn names_that_are_empty_or_not_plain_text_are_rejected() {
        let bad = Err(Rejection::BadFileName);
        assert_eq!(decode(COMMAND_READ_FILE, NO_ARGS, &ROUND), bad);
        assert_eq!(decode(COMMAND_READ_FILE, name_words(b"a b"), &ROUND), bad);
        assert_eq!(decode(COMMAND_READ_FILE, name_words(b"a\0b"), &ROUND), bad);
        assert_eq!(
            decode(COMMAND_READ_FILE, name_words(&[0xC3, 0xA9]), &ROUND),
            bad
        );
    }

    #[test]
    fn listing_files_takes_no_arguments() {
        assert_eq!(
            decode(COMMAND_LIST_FILES, NO_ARGS, &ROUND),
            Ok(DebugCommand::ListFiles)
        );
    }

    #[test]
    fn unknown_commands_are_rejected() {
        for code in [COMMAND_NONE, COMMAND_LAST_FRAME + 1, u32::MAX] {
            assert_eq!(
                decode(code, NO_ARGS, &ROUND),
                Err(Rejection::UnknownCommand)
            );
        }
    }

    #[test]
    fn a_tap_is_a_gesture_that_stays_put() {
        let at = TouchPoint::new(233, 100);
        assert_eq!(
            decode(COMMAND_TAP, [233, 100, 0, 0], &ROUND),
            Ok(DebugCommand::Touch(Gesture { from: at, to: at }))
        );
    }

    #[test]
    fn a_swipe_keeps_both_ends() {
        assert_eq!(
            decode(COMMAND_SWIPE, [380, 233, 90, 240], &ROUND),
            Ok(DebugCommand::Touch(Gesture {
                from: TouchPoint::new(380, 233),
                to: TouchPoint::new(90, 240),
            }))
        );
    }

    #[test]
    fn coordinates_off_the_panel_are_rejected() {
        let outside = Err(Rejection::OutsidePanel);
        assert_eq!(decode(COMMAND_TAP, [466, 233, 0, 0], &ROUND), outside);
        assert_eq!(decode(COMMAND_TAP, [233, 466, 0, 0], &ROUND), outside);
        assert_eq!(decode(COMMAND_TAP, [320, 0, 0, 0], &RECTANGULAR), outside);
        assert_eq!(decode(COMMAND_SWIPE, [233, 233, 233, 466], &ROUND), outside);
        assert_eq!(decode(COMMAND_SWIPE, [466, 233, 233, 233], &ROUND), outside);
    }

    #[test]
    fn coordinates_too_large_for_a_touch_point_do_not_wrap_onto_the_panel() {
        let wraps_to_233 = 65_536 + 233;
        assert_eq!(
            decode(COMMAND_TAP, [wraps_to_233, 233, 0, 0], &ROUND),
            Err(Rejection::OutsidePanel)
        );
        assert_eq!(
            decode(COMMAND_TAP, [233, wraps_to_233, 0, 0], &ROUND),
            Err(Rejection::OutsidePanel)
        );
    }

    #[test]
    fn a_round_panel_rejects_its_corners_and_a_rectangular_one_does_not() {
        assert_eq!(
            decode(COMMAND_TAP, NO_ARGS, &ROUND),
            Err(Rejection::OutsidePanel)
        );
        let corner = TouchPoint::new(0, 0);
        assert_eq!(
            decode(COMMAND_TAP, NO_ARGS, &RECTANGULAR),
            Ok(DebugCommand::Touch(Gesture {
                from: corner,
                to: corner
            }))
        );
    }

    #[test]
    fn rejection_codes_differ_from_done_and_from_each_other() {
        let codes = [
            RESULT_DONE,
            Rejection::UnknownCommand.code(),
            Rejection::UnknownPage.code(),
            Rejection::OutsidePanel.code(),
        ];
        for (index, code) in codes.iter().enumerate() {
            assert_ne!(*code, 0);
            assert!(!codes[..index].contains(code));
        }
    }

    #[test]
    fn a_tap_is_a_press_and_a_release_at_the_same_point() {
        let at = TouchPoint::new(120, 300);
        let events: Vec<TouchEvent> = Gesture { from: at, to: at }.events().collect();
        assert_eq!(
            events,
            [TouchEvent::Press(at), TouchEvent::Release(at)].to_vec()
        );
    }

    #[test]
    fn a_swipe_presses_drags_evenly_and_releases_at_its_end() {
        let from = TouchPoint::new(400, 200);
        let to = TouchPoint::new(80, 280);
        let events: Vec<TouchEvent> = Gesture { from, to }.events().collect();

        assert_eq!(events.len() as u32, SWIPE_DRAG_STEPS + 2);
        assert_eq!(events.first(), Some(&TouchEvent::Press(from)));
        assert_eq!(events.last(), Some(&TouchEvent::Release(to)));
        assert_eq!(events[1], TouchEvent::Drag(TouchPoint::new(320, 220)));
        assert_eq!(
            events[SWIPE_DRAG_STEPS as usize],
            TouchEvent::Drag(to),
            "the last drag reaches the end"
        );
    }
}
