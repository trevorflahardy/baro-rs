//! Lets a host drive the running device through a debug probe.
//!
//! `scripts/device_ctl.py` (`make device-goto` / `device-tap` /
//! `device-swipe`) looks up [`BARO_DEBUG_MAILBOX`] in the firmware ELF and
//! writes a request id, arguments and a command code into it. [`run`] polls
//! the command word, carries the command out and stores the request id and a
//! result for the host to read back. The word layout and the codes are in
//! `baro_core::diagnostics::debug_command`.
//!
//! Touch commands are logged without their coordinates: taps on the Wi-Fi
//! keyboard would spell out the password.
//!
//! Only built with the `debug-mailbox` feature, which release images leave
//! off.

use core::fmt::{self, Debug, Write};

use baro_core::app_state::GlobalStateType;
use baro_core::diagnostics::debug_command::{
    ARG_WORDS, COMMAND_NONE, DATA_BYTES, DATA_INFO_TOTAL_BYTES, DATA_INFO_VALID_BYTES,
    DATA_INFO_WORDS, DebugCommand, FileName, MAILBOX_MAGIC, MAILBOX_WORDS, RESULT_DONE, Rejection,
    WORD_ACK_ID, WORD_COMMAND, WORD_FIRST_ARG, WORD_REQUEST_ID, WORD_RESULT, decode,
};
use baro_core::diagnostics::{DEVICE_STATUS, FrameSample, RENDER_BENCH_REPORT};
use baro_core::display_manager::{DisplayRequest, get_display_sender};
use baro_core::display_profile::DisplayProfile;
use baro_core::storage::sd_card::{SdCardManager, SdCardManagerError};
use baro_core::ui::core::TouchEvent;
use embassy_time::{Duration, Timer};
use heapless::String;
use log::{info, warn};
use portable_atomic::{AtomicU8, AtomicU32, Ordering};

/// How often the command word is checked.
const MAILBOX_POLL_INTERVAL_MS: u64 = 50;

/// Time between two touch events of one gesture, so a tap is held and a
/// swipe moves about as long as a finger's would.
const GESTURE_EVENT_INTERVAL_MS: u64 = 20;

/// What the panic record reads after a host asks for a panic.
const REQUESTED_PANIC_MESSAGE: &str = "requested through the debug mailbox";

/// The mailbox words; the first is the magic the host checks before writing.
///
/// The name is read by `scripts/device_ctl.py`.
#[used]
#[unsafe(no_mangle)]
static BARO_DEBUG_MAILBOX: [AtomicU32; MAILBOX_WORDS] = [
    AtomicU32::new(MAILBOX_MAGIC),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(COMMAND_NONE),
    AtomicU32::new(0),
    AtomicU32::new(0),
];

/// What the file commands answer in: a directory listing as text, or a
/// piece of a file.
///
/// The name is read by `scripts/device_ctl.py`.
#[used]
#[unsafe(no_mangle)]
static BARO_DEBUG_DATA: [AtomicU8; DATA_BYTES] = [const { AtomicU8::new(0) }; DATA_BYTES];

/// How much of [`BARO_DEBUG_DATA`] is valid, and the length of the whole
/// file or listing it is a piece of.
///
/// The name is read by `scripts/device_ctl.py`.
#[used]
#[unsafe(no_mangle)]
static BARO_DEBUG_DATA_INFO: [AtomicU32; DATA_INFO_WORDS] = [AtomicU32::new(0), AtomicU32::new(0)];

/// A command as the log shows it: a touch without its coordinates.
struct Logged(DebugCommand);

impl Debug for Logged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            DebugCommand::Touch(_) => f.write_str("Touch"),
            command => command.fmt(f),
        }
    }
}

/// The shared state the file commands reach the SD card through.
type AppStateRef<S, D, T> = &'static GlobalStateType<'static, S, D, T>;

/// Carry out commands as a host writes them; `profile` is the panel taps
/// and swipes must land on, and `app_state` holds the SD card.
pub async fn run<S, D, T>(profile: DisplayProfile, app_state: AppStateRef<S, D, T>) -> !
where
    S: embedded_hal::spi::SpiDevice<u8>,
    D: embedded_hal::delay::DelayNs,
    T: embedded_sdmmc::TimeSource,
{
    info!("Debug mailbox ready");
    loop {
        Timer::after(Duration::from_millis(MAILBOX_POLL_INTERVAL_MS)).await;

        let code = BARO_DEBUG_MAILBOX[WORD_COMMAND].swap(COMMAND_NONE, Ordering::SeqCst);
        if code == COMMAND_NONE {
            continue;
        }
        // The probe halts the chip while it writes, so the id and the
        // arguments are already in place when the command word is.
        let request_id = BARO_DEBUG_MAILBOX[WORD_REQUEST_ID].load(Ordering::SeqCst);
        let args: [u32; ARG_WORDS] = core::array::from_fn(|index| {
            BARO_DEBUG_MAILBOX[WORD_FIRST_ARG + index].load(Ordering::SeqCst)
        });

        let result = match decode(code, args, &profile) {
            Ok(DebugCommand::Panic) => {
                // Acknowledged first: nothing runs after the panic.
                BARO_DEBUG_MAILBOX[WORD_RESULT].store(RESULT_DONE, Ordering::SeqCst);
                BARO_DEBUG_MAILBOX[WORD_ACK_ID].store(request_id, Ordering::SeqCst);
                panic!("{}", REQUESTED_PANIC_MESSAGE);
            }
            Ok(command) => {
                info!("Debug mailbox: {:?}", Logged(command));
                match carry_out(command, app_state).await {
                    Ok(()) => RESULT_DONE,
                    Err(rejection) => {
                        warn!(
                            "Debug mailbox: {:?} failed: {:?}",
                            Logged(command),
                            rejection
                        );
                        rejection.code()
                    }
                }
            }
            Err(rejection) => {
                warn!(
                    "Debug mailbox: rejected command {} {:?}: {:?}",
                    code, args, rejection
                );
                rejection.code()
            }
        };
        BARO_DEBUG_MAILBOX[WORD_RESULT].store(result, Ordering::SeqCst);
        BARO_DEBUG_MAILBOX[WORD_ACK_ID].store(request_id, Ordering::SeqCst);
    }
}

/// Hand the command to the display manager the way the firmware's own
/// navigation and the touch task do. A press and a release wait for room in
/// the channel, since a gesture that lost either would leave a page
/// mid-touch; a drag is dropped when the channel is full, as the touch task
/// drops one.
async fn carry_out<S, D, T>(
    command: DebugCommand,
    app_state: AppStateRef<S, D, T>,
) -> Result<(), Rejection>
where
    S: embedded_hal::spi::SpiDevice<u8>,
    D: embedded_hal::delay::DelayNs,
    T: embedded_sdmmc::TimeSource,
{
    let display_sender = get_display_sender();
    match command {
        DebugCommand::GoTo(page) => {
            display_sender
                .send(DisplayRequest::NavigateToPage(page))
                .await;
        }
        // Handled in `run`, which must acknowledge before it panics.
        DebugCommand::Panic => {}
        DebugCommand::ListFiles => {
            let mut state = app_state.lock().await;
            let storage = state.storage_manager_mut().ok_or(Rejection::NoCard)?;
            list_files(storage.sd_card()).map_err(file_error)?;
        }
        DebugCommand::ReadFile { name, offset } => {
            let mut state = app_state.lock().await;
            let storage = state.storage_manager_mut().ok_or(Rejection::NoCard)?;
            read_file(storage.sd_card(), name, offset).map_err(file_error)?;
        }
        DebugCommand::RenderBench { frames } => {
            RENDER_BENCH_REPORT.reset();
            display_sender
                .send(DisplayRequest::Benchmark { frames })
                .await;
            publish_text(format_args!("{}", RENDER_BENCH_REPORT.wait().await));
        }
        DebugCommand::LastFrame => match DEVICE_STATUS.snapshot().frames {
            Some(report) => publish_text(format_args!("{}\n", LastFrame(report.last))),
            None => publish_text(format_args!("no frame drawn yet\n")),
        },
        DebugCommand::Touch(gesture) => {
            for event in gesture.events() {
                let request = DisplayRequest::HandleTouch(event);
                if matches!(event, TouchEvent::Drag(_)) {
                    let _ = display_sender.try_send(request);
                } else {
                    display_sender.send(request).await;
                }
                Timer::after(Duration::from_millis(GESTURE_EVENT_INTERVAL_MS)).await;
            }
        }
    }
    Ok(())
}

fn file_error(error: SdCardManagerError) -> Rejection {
    warn!("Debug mailbox: SD card: {:?}", error);
    Rejection::FileError
}

/// Publish the root directory as `<name> <bytes>` lines. A listing longer
/// than the buffer is cut short.
fn list_files<S, D, T>(card: &SdCardManager<S, D, T>) -> Result<(), SdCardManagerError>
where
    S: embedded_hal::spi::SpiDevice<u8>,
    D: embedded_hal::delay::DelayNs,
    T: embedded_sdmmc::TimeSource,
{
    let mut listing: String<DATA_BYTES> = String::new();
    card.list_root(|entry| {
        let _ = writeln!(listing, "{} {}", entry.name, entry.size);
    })?;
    publish(listing.as_bytes(), listing.len());
    Ok(())
}

/// Publish the piece of `name` that starts at `offset`.
fn read_file<S, D, T>(
    card: &SdCardManager<S, D, T>,
    name: FileName,
    offset: u32,
) -> Result<(), SdCardManagerError>
where
    S: embedded_hal::spi::SpiDevice<u8>,
    D: embedded_hal::delay::DelayNs,
    T: embedded_sdmmc::TimeSource,
{
    let mut piece = [0; DATA_BYTES];
    let chunk = card.read_file_chunk(name.as_str(), offset, &mut piece)?;
    publish(&piece[..chunk.bytes_read], chunk.file_bytes as usize);
    Ok(())
}

/// The last frame's timing as the host prints it, in microseconds.
struct LastFrame(FrameSample);

impl fmt::Display for LastFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(frame) = self;
        write!(
            f,
            "draw {} us, flush {} us, sent ",
            frame.draw_micros, frame.flush_micros
        )?;
        match frame.flushed {
            Some(size) => write!(f, "{}x{}", size.width, size.height),
            None => f.write_str("nothing"),
        }
    }
}

/// Publish text for the host; what does not fit the buffer is cut off.
fn publish_text(text: fmt::Arguments<'_>) {
    let mut line: String<DATA_BYTES> = String::new();
    let _ = line.write_fmt(text);
    publish(line.as_bytes(), line.len());
}

/// Put `bytes` in the data buffer for the host, with the length of the
/// whole thing they are a piece of.
fn publish(bytes: &[u8], total_bytes: usize) {
    for (slot, byte) in BARO_DEBUG_DATA.iter().zip(bytes) {
        slot.store(*byte, Ordering::Relaxed);
    }
    let words = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    BARO_DEBUG_DATA_INFO[DATA_INFO_VALID_BYTES].store(words(bytes.len()), Ordering::SeqCst);
    BARO_DEBUG_DATA_INFO[DATA_INFO_TOTAL_BYTES].store(words(total_bytes), Ordering::SeqCst);
}
