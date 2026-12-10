//! What the radio is doing, as pages show it.

extern crate alloc;
use alloc::vec::Vec;

use super::text::NetworkName;

/// Most networks a scan keeps. Each one costs a few dozen bytes in every
/// snapshot handed to a page.
pub const MAX_SCAN_RESULTS: usize = 12;

/// Strongest signal at which a network shows fewer than all bars, and the
/// thresholds below it, strongest first (dBm).
const SIGNAL_BAR_THRESHOLDS_DBM: [i8; SIGNAL_BARS_MAX as usize] = [-55, -67, -75, -85];

/// Bars in the signal-strength icon.
pub const SIGNAL_BARS_MAX: u8 = 4;

/// A network a scan found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScannedNetwork {
    pub name: NetworkName,
    /// Received signal strength.
    pub signal_dbm: i8,
    /// Whether joining needs a passphrase.
    pub secured: bool,
}

impl ScannedNetwork {
    /// How many of the [`SIGNAL_BARS_MAX`] bars the signal fills; at least
    /// one, as the network was heard.
    pub fn signal_bars(&self) -> u8 {
        let below = SIGNAL_BAR_THRESHOLDS_DBM
            .iter()
            .filter(|threshold| self.signal_dbm < **threshold)
            .count() as u8;
        (SIGNAL_BARS_MAX - below).max(1)
    }
}

/// The networks worth listing from what a scan heard: one entry per name
/// (its strongest access point), hidden networks left out, strongest first,
/// at most [`MAX_SCAN_RESULTS`].
pub fn networks_to_list(heard: impl IntoIterator<Item = ScannedNetwork>) -> Vec<ScannedNetwork> {
    let mut listed: Vec<ScannedNetwork> = Vec::new();
    for network in heard.into_iter().filter(|network| !network.name.is_empty()) {
        match listed.iter_mut().find(|known| known.name == network.name) {
            Some(known) if known.signal_dbm < network.signal_dbm => *known = network,
            Some(_) => {}
            None => listed.push(network),
        }
    }
    listed.sort_by_key(|network| core::cmp::Reverse(network.signal_dbm));
    listed.truncate(MAX_SCAN_RESULTS);
    listed
}

/// Why joining a network did not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinFailure {
    /// The network turned the passphrase down.
    WrongPassword,
    /// No network of that name answered.
    NotFound,
    /// Joined, but no address was handed out.
    NoAddress,
    /// No answer in time.
    TimedOut,
    /// The link was up and then went away.
    LinkLost,
    /// The radio refused or failed for another reason.
    Refused,
}

impl JoinFailure {
    /// One line for the user.
    pub const fn label(self) -> &'static str {
        match self {
            Self::WrongPassword => "Wrong password",
            Self::NotFound => "Network not found",
            Self::NoAddress => "No address from network",
            Self::TimedOut => "No answer from network",
            Self::LinkLost => "Connection lost",
            Self::Refused => "Could not join",
        }
    }
}

/// The station's link to a network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkState {
    /// Not on a network and not trying to be.
    #[default]
    Idle,
    /// Joining this network.
    Joining(NetworkName),
    /// On this network; the address is known once it has been handed out.
    Connected {
        name: NetworkName,
        ipv4: Option<[u8; 4]>,
    },
    /// The last attempt to join, or to stay on, this network failed.
    Failed {
        name: NetworkName,
        reason: JoinFailure,
    },
}

impl LinkState {
    /// The network the link is about, if any.
    pub fn network(&self) -> Option<&NetworkName> {
        match self {
            Self::Idle => None,
            Self::Joining(name) | Self::Connected { name, .. } | Self::Failed { name, .. } => {
                Some(name)
            }
        }
    }

    pub const fn is_connected(&self) -> bool {
        matches!(self, Self::Connected { .. })
    }
}

/// Where the last scan for networks stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScanState {
    #[default]
    NotScanned,
    Scanning,
    Done,
    Failed,
}

/// Everything the radio reports to the pages.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WifiState {
    pub link: LinkState,
    /// The network saved on the card, which the device joins by itself.
    pub saved: Option<NetworkName>,
    pub scan: ScanState,
    /// What the last scan found, as [`networks_to_list`] keeps it.
    pub networks: Vec<ScannedNetwork>,
    /// Join attempts started since boot. A page that asked for a join
    /// waits for an outcome from a later attempt than the one it last saw.
    pub join_attempts: u32,
}

impl WifiState {
    pub const fn new() -> Self {
        Self {
            link: LinkState::Idle,
            saved: None,
            scan: ScanState::NotScanned,
            networks: Vec::new(),
            join_attempts: 0,
        }
    }

    /// Record a join that never reached the radio (its queue was full) as
    /// an attempt that failed, so the page waiting for it is not left on
    /// "Joining..." with no outcome.
    pub fn record_dropped_join(&mut self, name: NetworkName) {
        self.join_attempts = self.join_attempts.wrapping_add(1);
        self.link = LinkState::Failed {
            name,
            reason: JoinFailure::Refused,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(name: &str, signal_dbm: i8) -> ScannedNetwork {
        ScannedNetwork {
            name: NetworkName::from_text(name).expect("fits"),
            signal_dbm,
            secured: true,
        }
    }

    #[test]
    fn the_list_keeps_the_strongest_of_each_name_strongest_first() {
        let listed = networks_to_list([
            heard("Office", -80),
            heard("Home", -60),
            heard("Office", -50),
            heard("", -30),
        ]);
        let names: Vec<&str> = listed.iter().map(|network| network.name.as_str()).collect();
        assert_eq!(names, ["Office", "Home"]);
        assert_eq!(listed[0].signal_dbm, -50);
    }

    #[test]
    fn a_dropped_join_ends_as_a_later_failed_attempt() {
        let mut state = WifiState::new();
        let name = NetworkName::truncated("Attic");
        let asked_at = state.join_attempts;
        state.record_dropped_join(name);
        assert!(state.join_attempts > asked_at);
        assert_eq!(
            state.link,
            LinkState::Failed {
                name,
                reason: JoinFailure::Refused
            }
        );
    }

    #[test]
    fn the_list_is_capped() {
        let names = [
            "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n",
        ];
        assert!(names.len() > MAX_SCAN_RESULTS);
        let listed = networks_to_list(
            names
                .iter()
                .enumerate()
                .map(|(index, name)| heard(name, -40 - index as i8)),
        );
        assert_eq!(listed.len(), MAX_SCAN_RESULTS);
        assert_eq!(listed[0].name.as_str(), "a");
    }

    #[test]
    fn bars_grow_with_the_signal_and_never_vanish() {
        assert_eq!(heard("a", -40).signal_bars(), SIGNAL_BARS_MAX);
        assert_eq!(heard("a", -60).signal_bars(), 3);
        assert_eq!(heard("a", -70).signal_bars(), 2);
        assert_eq!(heard("a", -95).signal_bars(), 1);
    }
}
