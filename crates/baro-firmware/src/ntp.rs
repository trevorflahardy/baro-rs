//! NTP time synchronisation over UDP.
//!
//! Plain SNTP is unauthenticated, and the result is written to the RTC and
//! stamps every stored sample, so replies are validated before being trusted:
//! they must come from the server that was asked, echo the random nonce sent
//! in the request, be a synchronised server-mode packet, and carry a time that
//! is not in the past relative to when this firmware could have been built.

use baro_core::app_state::{AppError, TimeSyncError};
use baro_core::diagnostics::is_plausible_unix_time;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpAddress, IpEndpoint, IpListenEndpoint};
use embassy_time::{Duration, with_timeout};
use esp_hal::rng::Rng;
use log::{error, info, warn};

/// UDP port NTP servers listen on.
const NTP_PORT: u16 = 123;

/// Servers tried in order.
const NTP_SERVERS: [IpEndpoint; 3] = [
    IpEndpoint::new(IpAddress::v4(162, 159, 200, 1), NTP_PORT), // pool.ntp.org
    IpEndpoint::new(IpAddress::v4(216, 239, 35, 0), NTP_PORT),  // time.google.com
    IpEndpoint::new(IpAddress::v4(216, 239, 35, 4), NTP_PORT),  // time.google.com
];

/// Size of an NTP packet without extension fields.
const NTP_PACKET_LEN: usize = 48;

/// First request byte: LI = 0 (no warning), VN = 3, Mode = 3 (client).
const NTP_CLIENT_HEADER: u8 = 0x1B;

/// Bit fields of the first header byte.
const NTP_MODE_MASK: u8 = 0b0000_0111;
const NTP_MODE_SERVER: u8 = 4;
const NTP_LEAP_SHIFT: u8 = 6;
/// Leap indicator value meaning "clock not synchronised".
const NTP_LEAP_UNSYNCHRONISED: u8 = 3;

/// Offset of the stratum byte, and the range that denotes a synchronised
/// server (0 is "kiss of death", 16 is unsynchronised).
const NTP_STRATUM_OFFSET: usize = 1;
const NTP_STRATUM_MIN: u8 = 1;
const NTP_STRATUM_MAX: u8 = 15;

/// Byte ranges of the timestamps used.
const NTP_ORIGINATE_TIMESTAMP: core::ops::Range<usize> = 24..32;
const NTP_TRANSMIT_TIMESTAMP: core::ops::Range<usize> = 40..48;
const NTP_TRANSMIT_SECONDS_OFFSET: usize = 40;

/// Seconds between the NTP epoch (1900) and the Unix epoch (1970).
const NTP_UNIX_EPOCH_OFFSET_SECS: u32 = 2_208_988_800;

/// How long to wait for a server's reply.
const NTP_REPLY_TIMEOUT_SECS: u64 = 5;

/// Socket buffer sizing.
const SOCKET_PACKET_SLOTS: usize = 4;
const SOCKET_BUFFER_LEN: usize = 128;
const RECEIVE_BUFFER_LEN: usize = 64;

/// Check a reply and extract the Unix time it carries.
///
/// `nonce` is the transmit timestamp that was sent in the request; a genuine
/// server echoes it back as the originate timestamp.
fn parse_reply(reply: &[u8], nonce: &[u8]) -> Option<u32> {
    if reply.len() < NTP_PACKET_LEN {
        warn!("NTP reply too short: {} bytes", reply.len());
        return None;
    }
    let header = reply[0];
    if header & NTP_MODE_MASK != NTP_MODE_SERVER {
        warn!("NTP reply is not a server-mode packet");
        return None;
    }
    if header >> NTP_LEAP_SHIFT == NTP_LEAP_UNSYNCHRONISED {
        warn!("NTP server reports an unsynchronised clock");
        return None;
    }
    let stratum = reply[NTP_STRATUM_OFFSET];
    if !(NTP_STRATUM_MIN..=NTP_STRATUM_MAX).contains(&stratum) {
        warn!("NTP reply has unusable stratum {}", stratum);
        return None;
    }
    if &reply[NTP_ORIGINATE_TIMESTAMP] != nonce {
        warn!("NTP reply does not echo this request; ignoring it");
        return None;
    }

    let seconds: [u8; 4] = reply[NTP_TRANSMIT_SECONDS_OFFSET..][..4].try_into().ok()?;
    let unix_time = u32::from_be_bytes(seconds).wrapping_sub(NTP_UNIX_EPOCH_OFFSET_SECS);
    // A time outside the plausible span is a faulty server, not the time:
    // taken up, it would be written to the DS3231 and stamp every reading.
    if !is_plausible_unix_time(unix_time) {
        warn!("NTP reply carries an implausible time: {}", unix_time);
        return None;
    }
    Some(unix_time)
}

/// Ask one server for the time.
#[allow(clippy::large_stack_frames)]
async fn query_server(stack: &embassy_net::Stack<'static>, server: IpEndpoint) -> Option<u32> {
    let mut rx_meta = [PacketMetadata::EMPTY; SOCKET_PACKET_SLOTS];
    let mut rx_buf = [0u8; SOCKET_BUFFER_LEN];
    let mut tx_meta = [PacketMetadata::EMPTY; SOCKET_PACKET_SLOTS];
    let mut tx_buf = [0u8; SOCKET_BUFFER_LEN];
    let mut socket = UdpSocket::new(*stack, &mut rx_meta, &mut rx_buf, &mut tx_meta, &mut tx_buf);

    // Port 0 lets the stack pick a random local port.
    if let Err(e) = socket.bind(IpListenEndpoint {
        addr: None,
        port: 0,
    }) {
        error!("UDP bind failed: {:?}", e);
        return None;
    }

    let mut request = [0u8; NTP_PACKET_LEN];
    request[0] = NTP_CLIENT_HEADER;
    Rng::new().read(&mut request[NTP_TRANSMIT_TIMESTAMP]);

    if let Err(e) = socket.send_to(&request, server).await {
        error!("UDP send failed: {:?}", e);
        return None;
    }

    // Keep listening until the timeout so a forged or stray packet cannot
    // displace the genuine reply.
    let receive = async {
        let mut reply = [0u8; RECEIVE_BUFFER_LEN];
        loop {
            match socket.recv_from(&mut reply).await {
                Ok((len, meta)) if meta.endpoint == server => {
                    if let Some(time) = parse_reply(&reply[..len], &request[NTP_TRANSMIT_TIMESTAMP])
                    {
                        return Some(time);
                    }
                }
                Ok((_, meta)) => warn!("Ignoring NTP reply from {}", meta.endpoint),
                Err(e) => {
                    error!("UDP recv failed: {:?}", e);
                    return None;
                }
            }
        }
    };

    match with_timeout(Duration::from_secs(NTP_REPLY_TIMEOUT_SECS), receive).await {
        Ok(time) => time,
        Err(_) => {
            error!(
                "NTP request timed out after {} seconds",
                NTP_REPLY_TIMEOUT_SECS
            );
            None
        }
    }
}

/// Synchronize time with an NTP server using UDP
///
/// Returns the current Unix timestamp from the first server that gives a
/// valid reply.
#[allow(clippy::large_stack_frames)]
pub async fn udp_time_sync(stack: &embassy_net::Stack<'static>) -> Result<u32, AppError> {
    stack.wait_config_up().await;
    info!("Network configured, starting NTP time sync");

    for server in NTP_SERVERS {
        info!("Trying NTP server {}", server);
        if let Some(unix_time) = query_server(stack, server).await {
            info!("NTP time: {} (unix)", unix_time);
            return Ok(unix_time);
        }
    }

    Err(TimeSyncError::AllServersFailed.into())
}
