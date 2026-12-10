//! Wi-Fi as the rest of the system sees it: what pages may ask for and what
//! the radio reports back.
//!
//! One firmware task owns the radio. The display manager passes it the
//! pages' requests through [`request`], which never waits; the task
//! publishes what it is doing in [`WIFI_STATE`], and the display manager
//! hands the active page a snapshot of it as `PageEvent::Wifi` whenever it
//! changes.

pub mod state;
pub mod text;

use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::{Channel, Receiver};
use log::warn;

pub use state::{
    JoinFailure, LinkState, MAX_SCAN_RESULTS, SIGNAL_BARS_MAX, ScanState, ScannedNetwork,
    WifiState, networks_to_list,
};
pub use text::{
    Credentials, InlineText, NETWORK_NAME_MAX_BYTES, NetworkName, PASSPHRASE_MAX_CHARS,
    PASSPHRASE_MIN_CHARS, Passphrase, is_passphrase_char,
};

/// Requests that can wait for the radio at once. A page asks for one thing
/// at a time; the rest is room for taps made while a join is under way.
pub const COMMAND_QUEUE_DEPTH: usize = 4;

/// What a page can ask of the radio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiCommand {
    /// Look for networks in range.
    Scan,
    /// Join a network; saved once the join worked.
    Join(Credentials),
    /// Leave the saved network and forget it.
    Forget,
}

static WIFI_COMMANDS: Channel<CriticalSectionRawMutex, WifiCommand, COMMAND_QUEUE_DEPTH> =
    Channel::new();

/// Hand `command` to the radio task. Never waits: when the queue is full
/// the command is dropped and `false` returned.
pub fn request(command: WifiCommand) -> bool {
    let sent = WIFI_COMMANDS.try_send(command).is_ok();
    if !sent {
        warn!("Wi-Fi request dropped: the radio is still busy");
    }
    sent
}

/// Ask the radio to join a network. A request that does not fit the
/// queue is published as a failed attempt, so the page that asked hears an
/// outcome either way.
pub fn request_join(credentials: Credentials) -> bool {
    let sent = request(WifiCommand::Join(credentials));
    if !sent {
        WIFI_STATE.update(|state| state.record_dropped_join(credentials.name));
    }
    sent
}

/// Where the radio task takes its commands from.
pub fn commands() -> Receiver<'static, CriticalSectionRawMutex, WifiCommand, COMMAND_QUEUE_DEPTH> {
    WIFI_COMMANDS.receiver()
}

/// Cross-task home of the [`WifiState`], with a revision that changes on
/// every update so a reader can tell whether it has seen the latest.
pub struct WifiStateStore {
    inner: Mutex<CriticalSectionRawMutex, RefCell<(WifiState, u32)>>,
}

impl Default for WifiStateStore {
    fn default() -> Self {
        Self::new()
    }
}

impl WifiStateStore {
    pub const fn new() -> Self {
        Self {
            inner: Mutex::new(RefCell::new((WifiState::new(), 0))),
        }
    }

    /// Change the state in place. `change` runs inside a critical section,
    /// so it must only assign fields.
    pub fn update(&self, change: impl FnOnce(&mut WifiState)) {
        self.inner.lock(|inner| {
            if let Ok(mut inner) = inner.try_borrow_mut() {
                change(&mut inner.0);
                inner.1 = inner.1.wrapping_add(1);
            }
        });
    }

    /// The revision of the state as it is now.
    pub fn revision(&self) -> u32 {
        self.inner
            .lock(|inner| inner.try_borrow().map(|inner| inner.1).unwrap_or_default())
    }

    /// A copy of the state as it is now, with its revision.
    pub fn snapshot(&self) -> (WifiState, u32) {
        self.inner.lock(|inner| {
            inner
                .try_borrow()
                .map(|inner| inner.clone())
                .unwrap_or_default()
        })
    }
}

/// The radio's state, written by the task that owns it.
pub static WIFI_STATE: WifiStateStore = WifiStateStore::new();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_update_moves_the_revision_on() {
        let store = WifiStateStore::new();
        let before = store.revision();
        store.update(|state| state.scan = ScanState::Scanning);
        assert_ne!(store.revision(), before);
        let (state, revision) = store.snapshot();
        assert_eq!(state.scan, ScanState::Scanning);
        assert_eq!(revision, store.revision());
    }

    #[test]
    fn a_request_is_dropped_rather_than_waited_for_when_the_queue_is_full() {
        let receiver = commands();
        while receiver.try_receive().is_ok() {}
        for _ in 0..COMMAND_QUEUE_DEPTH {
            assert!(request(WifiCommand::Scan));
        }
        assert!(!request(WifiCommand::Forget));
        while receiver.try_receive().is_ok() {}
    }
}
