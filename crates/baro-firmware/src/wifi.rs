//! The one task that owns the radio.
//!
//! Pages ask for a scan, a join or to forget the saved network through
//! [`baro_core::wifi::request`]; this task carries the requests out one at
//! a time (the driver's calls must not overlap), publishes what happens in
//! [`WIFI_STATE`] and [`DEVICE_STATUS`], and tells the display. It joins
//! the network saved on the card at boot without holding boot up, and joins
//! it again when the link goes away.
//!
//! A successful join saves the network on the card and hands the time NTP
//! gives to the time keeper. The passphrase is never logged.

use baro_core::diagnostics::{DEVICE_STATUS, WifiLink};
use baro_core::display_manager::{DisplayRequest, get_display_sender};
use baro_core::wifi::{
    self, Credentials, JoinFailure, LinkState, MAX_SCAN_RESULTS, NetworkName, ScanState,
    ScannedNetwork, WIFI_STATE, WifiCommand, WifiState, networks_to_list,
};
use embassy_futures::select::{Either, select};
use embassy_net::Stack;
use embassy_time::{Duration, Timer, with_timeout};
use esp_radio::wifi::ap::AccessPointInfo;
use esp_radio::wifi::scan::ScanConfig;
use esp_radio::wifi::sta::StationConfig;
use esp_radio::wifi::{
    AuthenticationMethod, AuthenticationMethodConfig, Config as WifiConfig, ConnectionError,
    DisconnectReason, Password, Ssid, WifiController, WifiError,
};
use log::{info, warn};

use crate::app_state::FirmwareState;
use crate::clock;
use crate::ntp::udp_time_sync;

/// Longest wait for the access point to accept the station. A wrong
/// passphrase normally ends sooner, when the handshake fails.
const JOIN_TIMEOUT_SECS: u64 = 20;

/// Longest wait for DHCP to hand out an address after joining.
const DHCP_TIMEOUT_SECS: u64 = 20;

/// Longest wait for the driver to confirm it left a network.
const DISCONNECT_TIMEOUT_SECS: u64 = 5;

/// Longest wait for a scan of every channel to finish.
const SCAN_TIMEOUT_SECS: u64 = 10;

/// Longest wait for NTP, over all its servers.
const TIME_SYNC_TIMEOUT_SECS: u64 = 20;

/// Time between attempts to join the saved network while off it.
const REJOIN_INTERVAL_SECS: u64 = 60;

/// Networks taken from the driver per scan: room for hidden networks and
/// several access points of one name before the list is cut to
/// [`MAX_SCAN_RESULTS`].
const SCAN_RESULTS_FROM_RADIO: usize = MAX_SCAN_RESULTS * 3;

/// What the task waits for between requests.
enum Event {
    Command(WifiCommand),
    LinkLost,
    RejoinDue,
}

/// The radio and what it needs to report.
pub struct Radio {
    controller: WifiController<'static>,
    stack: Stack<'static>,
    app_state: &'static FirmwareState,
    /// The network saved on the card.
    saved: Option<Credentials>,
}

impl Radio {
    pub fn new(
        controller: WifiController<'static>,
        stack: Stack<'static>,
        app_state: &'static FirmwareState,
    ) -> Self {
        Self {
            controller,
            stack,
            app_state,
            saved: None,
        }
    }

    /// Join the saved network, then carry requests out for ever.
    pub async fn run(mut self) -> ! {
        self.saved = self.app_state.lock().await.load_saved_network();
        let saved_name = self.saved.map(|saved| saved.name);
        publish(|state| state.saved = saved_name);
        if let Some(saved) = self.saved {
            self.join(saved).await;
        }
        loop {
            match self.next_event().await {
                Event::Command(command) => self.carry_out(command).await,
                Event::LinkLost => self.on_link_lost(),
                Event::RejoinDue => {
                    if let Some(saved) = self.saved {
                        self.join(saved).await;
                    }
                }
            }
        }
    }

    /// Wait for a request, or for the link to change. Only a link that is
    /// up is watched: the driver answers at once while it is down.
    async fn next_event(&self) -> Event {
        let commands = wifi::commands();
        if self.controller.is_connected() {
            match select(
                commands.receive(),
                self.controller.wait_for_disconnect_async(),
            )
            .await
            {
                Either::First(command) => Event::Command(command),
                Either::Second(_) => Event::LinkLost,
            }
        } else if self.saved.is_some() {
            let rejoin = Timer::after(Duration::from_secs(REJOIN_INTERVAL_SECS));
            match select(commands.receive(), rejoin).await {
                Either::First(command) => Event::Command(command),
                Either::Second(()) => Event::RejoinDue,
            }
        } else {
            Event::Command(commands.receive().await)
        }
    }

    async fn carry_out(&mut self, command: WifiCommand) {
        match command {
            WifiCommand::Scan => self.scan().await,
            WifiCommand::Join(credentials) => self.join(credentials).await,
            WifiCommand::Forget => self.forget().await,
        }
    }

    fn on_link_lost(&self) {
        let Some(name) = self.saved.map(|saved| saved.name) else {
            publish(|state| state.link = LinkState::Idle);
            return;
        };
        warn!("Wi-Fi link to {} lost", name.as_str());
        publish(|state| {
            state.link = LinkState::Failed {
                name,
                reason: JoinFailure::LinkLost,
            }
        });
    }

    /// Look for networks in range and publish what was heard.
    async fn scan(&mut self) {
        publish(|state| state.scan = ScanState::Scanning);
        let config = ScanConfig::default().with_max(SCAN_RESULTS_FROM_RADIO);
        let timeout = Duration::from_secs(SCAN_TIMEOUT_SECS);
        let heard = match with_timeout(timeout, self.controller.scan_async(&config)).await {
            Ok(Ok(heard)) => heard,
            Ok(Err(e)) => {
                warn!("Wi-Fi scan failed: {:?}", e);
                publish(|state| state.scan = ScanState::Failed);
                return;
            }
            Err(_) => {
                warn!("Wi-Fi scan gave no result in {} s", SCAN_TIMEOUT_SECS);
                publish(|state| state.scan = ScanState::Failed);
                return;
            }
        };
        let networks = networks_to_list(heard.iter().map(scanned_network));
        info!("Wi-Fi scan heard {} networks", networks.len());
        publish(|state| {
            state.scan = ScanState::Done;
            state.networks = networks;
        });
    }

    /// Join the network `credentials` name; on success save it and fetch
    /// the time.
    async fn join(&mut self, credentials: Credentials) {
        let name = credentials.name;
        // Counted before anything can fail, so the page that asked takes
        // even an early failure as the outcome of its request.
        publish(|state| {
            state.join_attempts = state.join_attempts.wrapping_add(1);
            state.link = LinkState::Joining(name);
        });
        let Some(config) = station_config(&credentials) else {
            warn!("Wi-Fi network {} cannot be configured", name.as_str());
            publish_outcome(Err(JoinFailure::Refused), name);
            return;
        };
        info!("Joining Wi-Fi network {}", name.as_str());
        let outcome = self.connect(&config).await;
        publish_outcome(outcome, name);
        if outcome.is_ok() {
            self.remember(credentials).await;
            self.sync_time().await;
        }
    }

    /// Leave any network, then join with `config` and wait for an address.
    async fn connect(&mut self, config: &WifiConfig) -> Result<Option<[u8; 4]>, JoinFailure> {
        self.disconnect().await;
        if let Err(e) = self.controller.set_config(config) {
            warn!("Wi-Fi configuration refused: {:?}", e);
            self.restore_station_mode();
            return Err(JoinFailure::Refused);
        }
        let join_timeout = Duration::from_secs(JOIN_TIMEOUT_SECS);
        match with_timeout(join_timeout, self.controller.connect_async()).await {
            Ok(Ok(_)) => {}
            Ok(Err(ConnectionError::Failed(info))) => {
                warn!("Wi-Fi join failed: {:?}", info.reason);
                return Err(failure_from(info.reason));
            }
            Ok(Err(e)) => {
                warn!("Wi-Fi join failed: {:?}", e);
                return Err(JoinFailure::Refused);
            }
            Err(_) => {
                // Dropping the wait does not stop the driver's attempt.
                self.disconnect().await;
                return Err(JoinFailure::TimedOut);
            }
        }
        let dhcp_timeout = Duration::from_secs(DHCP_TIMEOUT_SECS);
        if with_timeout(dhcp_timeout, self.stack.wait_config_up())
            .await
            .is_err()
        {
            warn!("No address from DHCP in {} s", DHCP_TIMEOUT_SECS);
            self.disconnect().await;
            return Err(JoinFailure::NoAddress);
        }
        Ok(self
            .stack
            .config_v4()
            .map(|config| config.address.address().octets()))
    }

    /// Leave the network, or stop an attempt under way.
    async fn disconnect(&mut self) {
        let timeout = Duration::from_secs(DISCONNECT_TIMEOUT_SECS);
        match with_timeout(timeout, self.controller.disconnect_async()).await {
            Ok(Ok(_)) | Ok(Err(WifiError::NotConnected)) => {}
            Ok(Err(e)) => warn!("Wi-Fi disconnect failed: {:?}", e),
            Err(_) => warn!(
                "Wi-Fi disconnect not confirmed in {} s",
                DISCONNECT_TIMEOUT_SECS
            ),
        }
    }

    /// A refused configuration leaves the radio stopped; put it back in
    /// station mode so scans keep working.
    fn restore_station_mode(&mut self) {
        let station = WifiConfig::Station(StationConfig::default());
        if let Err(e) = self.controller.set_config(&station) {
            warn!("Wi-Fi station mode not restored: {:?}", e);
        }
    }

    /// Save a network that was joined, unless it is the saved one already.
    async fn remember(&mut self, credentials: Credentials) {
        if self.saved == Some(credentials) {
            return;
        }
        self.saved = Some(credentials);
        let saved_name = credentials.name;
        publish(|state| state.saved = Some(saved_name));
        if !self.app_state.lock().await.save_network(Some(&credentials)) {
            warn!("Wi-Fi network joined but not saved on the card");
        }
    }

    /// Leave the network and remove it from the card.
    async fn forget(&mut self) {
        self.disconnect().await;
        self.saved = None;
        publish(|state| {
            state.saved = None;
            state.link = LinkState::Idle;
        });
        if !self.app_state.lock().await.save_network(None) {
            warn!("Saved Wi-Fi network not removed from the card");
        }
    }

    /// Ask NTP for the time and hand it to the time keeper.
    async fn sync_time(&self) {
        let timeout = Duration::from_secs(TIME_SYNC_TIMEOUT_SECS);
        match with_timeout(timeout, udp_time_sync(&self.stack)).await {
            Ok(Ok(unix_secs)) => clock::offer_network_time(unix_secs),
            Ok(Err(e)) => warn!("Time sync failed: {:?}", e),
            Err(_) => warn!("Time sync gave no answer in {} s", TIME_SYNC_TIMEOUT_SECS),
        }
    }
}

/// The station configuration for `credentials`: open without a
/// passphrase, WPA2 personal with one. ESP-IDF takes the mode as the
/// weakest to accept; whether WPA3 networks join is not yet checked.
fn station_config(credentials: &Credentials) -> Option<WifiConfig> {
    let ssid = Ssid::try_from(credentials.name.as_str()).ok()?;
    let authentication = if credentials.passphrase.is_empty() {
        AuthenticationMethodConfig::Open
    } else {
        AuthenticationMethodConfig::Wpa2Personal(
            Password::try_from(credentials.passphrase.expose()).ok()?,
        )
    };
    Some(WifiConfig::Station(
        StationConfig::default()
            .with_ssid(ssid)
            .with_authentication(authentication),
    ))
}

/// What the user is told for the driver's reason a join ended.
fn failure_from(reason: DisconnectReason) -> JoinFailure {
    match reason {
        DisconnectReason::FourWayHandshakeTimeout
        | DisconnectReason::HandshakeTimeout
        | DisconnectReason::AuthenticationFailed
        | DisconnectReason::AuthenticationExpired
        | DisconnectReason::MicFailure => JoinFailure::WrongPassword,
        DisconnectReason::NoAccessPointFound
        | DisconnectReason::NoAccessPointFoundWithCompatibleSecurity
        | DisconnectReason::NoAccessPointFoundInAuthmodeThreshold
        | DisconnectReason::NoAccessPointFoundInRssiThreshold => JoinFailure::NotFound,
        DisconnectReason::BeaconTimeout => JoinFailure::TimedOut,
        _ => JoinFailure::Refused,
    }
}

/// A heard access point as the pages list it.
fn scanned_network(heard: &AccessPointInfo) -> ScannedNetwork {
    ScannedNetwork {
        name: NetworkName::truncated(heard.ssid.as_str()),
        signal_dbm: heard.signal_strength,
        secured: !matches!(heard.auth_method, None | Some(AuthenticationMethod::None)),
    }
}

/// Publish the end of a join attempt.
fn publish_outcome(outcome: Result<Option<[u8; 4]>, JoinFailure>, name: NetworkName) {
    match outcome {
        Ok(_) => info!("Joined Wi-Fi network {}", name.as_str()),
        Err(reason) => info!("Not joined to {}: {}", name.as_str(), reason.label()),
    }
    publish(|state| {
        state.link = match outcome {
            Ok(ipv4) => LinkState::Connected { name, ipv4 },
            Err(reason) => LinkState::Failed { name, reason },
        }
    });
}

/// Change the published state, mirror it in the device status and tell the
/// display.
fn publish(change: impl FnOnce(&mut WifiState)) {
    WIFI_STATE.update(change);
    let (state, _) = WIFI_STATE.snapshot();
    DEVICE_STATUS.update(|status| status.wifi = Some(device_link(&state)));
    let _ = get_display_sender().try_send(DisplayRequest::RefreshWifi);
}

/// The link as the diagnostics page and the heartbeat report it.
fn device_link(state: &WifiState) -> WifiLink {
    match state.link {
        LinkState::Connected { ipv4, .. } => WifiLink::Connected { ipv4 },
        _ if state.saved.is_some() => WifiLink::Offline,
        _ => WifiLink::NotConfigured,
    }
}
