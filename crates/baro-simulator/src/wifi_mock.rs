//! A pretend radio: made-up networks in range, and joins that succeed or
//! fail at once.
//!
//! Every network takes [`MOCK_PASSPHRASE`]; any other password is wrong.
//! Open networks join without one.

use baro_core::wifi::{
    Credentials, JoinFailure, LinkState, NetworkName, ScanState, ScannedNetwork, WifiCommand,
    WifiState, networks_to_list,
};

/// The password every secured mock network accepts.
pub const MOCK_PASSPHRASE: &str = "baro-sim-pass";

/// Address the mock network hands out.
const MOCK_IPV4: [u8; 4] = [192, 168, 4, 27];

/// Name, signal (dBm) and whether a password is needed, of each network the
/// mock scan hears. The second "Greenhouse" is a weaker access point of the
/// same network; "Cafe Ole" has a non-ASCII letter the fonts lack.
const MOCK_NETWORKS: [(&str, i8, bool); 9] = [
    ("Greenhouse", -47, true),
    ("Library Guest", -58, false),
    ("Attic", -63, true),
    ("Café Olé", -69, true),
    ("Workshop 5G", -72, true),
    ("Greenhouse", -81, true),
    ("Neighbours Extender Upstairs", -84, true),
    ("Boathouse", -90, true),
    ("", -66, true),
];

/// What the simulator's radio is doing.
pub struct MockWifi {
    state: WifiState,
}

impl MockWifi {
    /// Not connected, nothing saved and nothing scanned.
    pub fn new() -> Self {
        Self {
            state: WifiState::new(),
        }
    }

    pub fn state(&self) -> &WifiState {
        &self.state
    }

    /// Put the radio in `state`, for a screenshot.
    pub fn set_state(&mut self, state: WifiState) {
        self.state = state;
    }

    /// Carry out `command` at once.
    pub fn handle(&mut self, command: WifiCommand) {
        match command {
            WifiCommand::Scan => {
                self.state.networks = mock_scan();
                self.state.scan = ScanState::Done;
            }
            WifiCommand::Join(credentials) => self.join(&credentials),
            WifiCommand::Forget => {
                self.state.saved = None;
                self.state.link = LinkState::Idle;
            }
        }
    }

    fn join(&mut self, credentials: &Credentials) {
        self.state.join_attempts += 1;
        let name = credentials.name;
        let secured = mock_scan()
            .iter()
            .find(|network| network.name == name)
            .is_none_or(|network| network.secured);
        let accepted = !secured || credentials.passphrase.expose() == MOCK_PASSPHRASE;
        self.state.link = if accepted {
            self.state.saved = Some(name);
            LinkState::Connected {
                name,
                ipv4: Some(MOCK_IPV4),
            }
        } else {
            LinkState::Failed {
                name,
                reason: JoinFailure::WrongPassword,
            }
        };
    }
}

/// What the mock scan finds, as the radio task would list it.
pub fn mock_scan() -> Vec<ScannedNetwork> {
    networks_to_list(
        MOCK_NETWORKS
            .iter()
            .map(|(name, signal_dbm, secured)| ScannedNetwork {
                name: NetworkName::truncated(name),
                signal_dbm: *signal_dbm,
                secured: *secured,
            }),
    )
}

/// A mock network's name.
pub fn mock_network(name: &str) -> NetworkName {
    NetworkName::truncated(name)
}

#[cfg(test)]
mod tests {
    use baro_core::wifi::Passphrase;

    use super::*;

    fn join(wifi: &mut MockWifi, name: &str, passphrase: &str) {
        wifi.handle(WifiCommand::Join(Credentials {
            name: mock_network(name),
            passphrase: Passphrase::from_text(passphrase).expect("fits"),
        }));
    }

    #[test]
    fn the_scan_lists_each_network_once_without_hidden_ones() {
        let networks = mock_scan();
        assert_eq!(networks.len(), MOCK_NETWORKS.len() - 2);
        assert_eq!(networks[0].name.as_str(), "Greenhouse");
    }

    #[test]
    fn the_right_password_joins_and_saves() {
        let mut wifi = MockWifi::new();
        join(&mut wifi, "Attic", MOCK_PASSPHRASE);
        assert!(wifi.state().link.is_connected());
        assert_eq!(wifi.state().saved, Some(mock_network("Attic")));
        assert_eq!(wifi.state().join_attempts, 1);
    }

    #[test]
    fn a_wrong_password_fails_and_saves_nothing() {
        let mut wifi = MockWifi::new();
        join(&mut wifi, "Attic", "not-the-one");
        assert!(matches!(
            wifi.state().link,
            LinkState::Failed {
                reason: JoinFailure::WrongPassword,
                ..
            }
        ));
        assert_eq!(wifi.state().saved, None);
    }

    #[test]
    fn an_open_network_needs_no_password() {
        let mut wifi = MockWifi::new();
        join(&mut wifi, "Library Guest", "");
        assert!(wifi.state().link.is_connected());
    }
}
