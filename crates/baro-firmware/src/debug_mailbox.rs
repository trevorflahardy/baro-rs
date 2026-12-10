//! Lets a host drive the running device through a debug probe.
//!
//! `scripts/device_ctl.py` (`make device-goto` / `device-tap` /
//! `device-swipe`) looks up [`BARO_DEBUG_MAILBOX`] in the firmware ELF and
//! writes a request id, arguments and a command code into it. [`run`] polls
//! the command word, carries the command out and stores the request id and a
//! result for the host to read back. The word layout and the codes are in
//! `baro_core::diagnostics::debug_command`.
//!
//! Only built with the `debug-mailbox` feature, which release images leave
//! off.

use baro_core::diagnostics::debug_command::{
    ARG_WORDS, COMMAND_NONE, DebugCommand, MAILBOX_MAGIC, MAILBOX_WORDS, RESULT_DONE, WORD_ACK_ID,
    WORD_COMMAND, WORD_FIRST_ARG, WORD_REQUEST_ID, WORD_RESULT, decode,
};
use baro_core::display_manager::{DisplayRequest, get_display_sender};
use baro_core::display_profile::DisplayProfile;
use baro_core::ui::core::TouchEvent;
use embassy_time::{Duration, Timer};
use log::{info, warn};
use portable_atomic::{AtomicU32, Ordering};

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

/// Carry out commands as a host writes them; `profile` is the panel taps
/// and swipes must land on.
pub async fn run(profile: DisplayProfile) -> ! {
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
                info!("Debug mailbox: {:?}", command);
                carry_out(command).await;
                RESULT_DONE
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
async fn carry_out(command: DebugCommand) {
    let display_sender = get_display_sender();
    match command {
        DebugCommand::GoTo(page) => {
            display_sender
                .send(DisplayRequest::NavigateToPage(page))
                .await;
        }
        // Handled in `run`, which must acknowledge before it panics.
        DebugCommand::Panic => {}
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
}
