//! NTP time synchronisation over UDP.

use baro_core::app_state::{AppError, TimeSyncError};
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpAddress, IpEndpoint, IpListenEndpoint};
use embassy_time::{Duration, with_timeout};
use log::{error, info};

/// Synchronize time with an NTP server using UDP
///
/// This function sends an NTP request and parses the response to get the current
/// Unix timestamp. The time can then be used to set the system clock for accurate
/// timestamping of sensor data and rollups.
#[allow(clippy::large_stack_frames)]
pub async fn udp_time_sync(stack: &embassy_net::Stack<'static>) -> Result<u32, AppError> {
    // Wait for network to be configured
    stack.wait_config_up().await;

    info!("Network configured, starting NTP time sync");

    // Print our IP address for debugging
    if let Some(config) = stack.config_v4() {
        info!("Our IP: {}", config.address.address());
        info!("Gateway: {:?}", config.gateway);
        info!("DNS: {:?}", config.dns_servers);
    } else {
        error!("WARNING: No IPv4 config available yet");
    }

    // NTP servers to try (pool.ntp.org and time.google.com)
    let ntp_servers = [
        IpEndpoint::new(IpAddress::v4(162, 159, 200, 1), 123), // pool.ntp.org
        IpEndpoint::new(IpAddress::v4(216, 239, 35, 0), 123),  // time.google.com
        IpEndpoint::new(IpAddress::v4(216, 239, 35, 4), 123),  // time.google.com
    ];

    // Try each server
    for (i, &ntp_server) in ntp_servers.iter().enumerate() {
        info!("Trying NTP server #{}: {}", i + 1, ntp_server);

        // UDP socket buffers
        let mut rx_meta: [PacketMetadata; 4] = [PacketMetadata::EMPTY; 4];
        let mut rx_buf: [u8; 128] = [0; 128];
        let mut tx_meta: [PacketMetadata; 4] = [PacketMetadata::EMPTY; 4];
        let mut tx_buf: [u8; 128] = [0; 128];

        let mut socket =
            UdpSocket::new(*stack, &mut rx_meta, &mut rx_buf, &mut tx_meta, &mut tx_buf);

        // Bind to any port (let OS choose)
        if let Err(e) = socket.bind(IpListenEndpoint {
            addr: None, // Changed from Some to None - let stack choose
            port: 0,    // Changed from fixed port to 0 - let OS assign
        }) {
            info!("UDP bind failed: {:?}", e);
            continue;
        }

        info!("Socket bound successfully");

        // NTP request packet (48 bytes, first byte 0x1B)
        // 0x1B = LI=0 (no warning), VN=3 (version 3), Mode=3 (client)
        let mut ntp_packet = [0u8; 48];
        ntp_packet[0] = 0x1B;

        info!("Sending NTP request to {}", ntp_server);

        if let Err(e) = socket.send_to(&ntp_packet, ntp_server).await {
            error!("UDP send failed: {:?}", e);
            continue;
        }

        info!("NTP request sent successfully, waiting for response...");
        // Add timeout to recv_from (5 seconds)
        let mut recv_buf = [0u8; 64];
        let recv_result =
            with_timeout(Duration::from_secs(5), socket.recv_from(&mut recv_buf)).await;

        match recv_result {
            Ok(Ok((len, endpoint))) => {
                info!("NTP response received from {} ({} bytes)", endpoint, len);

                if len < 48 {
                    info!("NTP response too short: {} bytes", len);
                    continue;
                }

                // Parse NTP response (Transmit Timestamp: bytes 40..44)
                let secs =
                    u32::from_be_bytes([recv_buf[40], recv_buf[41], recv_buf[42], recv_buf[43]]);
                // NTP epoch starts in 1900, Unix in 1970
                let unix_time = secs.wrapping_sub(2_208_988_800);
                info!("NTP time: {} (unix)", unix_time);

                return Ok(unix_time);
            }
            Ok(Err(e)) => {
                error!("UDP recv failed: {:?}", e);
                continue;
            }
            Err(_) => {
                error!("NTP request timed out after 5 seconds");
                continue;
            }
        }
    }

    Err(TimeSyncError::AllServersFailed.into())
}
