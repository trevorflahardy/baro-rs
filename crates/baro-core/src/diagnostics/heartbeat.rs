//! The heartbeat log line: one line that says the device is alive and how
//! it is doing. A heartbeat that stops arriving means the device hung.

use core::fmt;

use super::status::{DeviceStatus, SdCardState, WifiLink};

const BYTES_PER_KIB: u32 = 1024;

/// Text for a fact nothing has reported yet.
const UNKNOWN_TEXT: &str = "--";

/// Formats a [`DeviceStatus`] as the heartbeat line.
pub struct Heartbeat<'a>(pub &'a DeviceStatus);

impl fmt::Display for Heartbeat<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let status = self.0;
        f.write_str("up ")?;
        match status.uptime_secs {
            Some(secs) => write!(f, "{secs} s")?,
            None => f.write_str(UNKNOWN_TEXT)?,
        }
        f.write_str(", heap ")?;
        match status.heap {
            Some(heap) => write!(
                f,
                "{} KiB used {} KiB free, internal {} KiB free",
                heap.used_bytes / BYTES_PER_KIB,
                heap.free_bytes / BYTES_PER_KIB,
                heap.internal_free_bytes / BYTES_PER_KIB
            )?,
            None => f.write_str(UNKNOWN_TEXT)?,
        }
        f.write_str(", sensors ")?;
        match status.sensors {
            Some(sensors) => write!(f, "{}/{}", sensors.answering, sensors.total)?,
            None => f.write_str(UNKNOWN_TEXT)?,
        }
        f.write_str(", Wi-Fi ")?;
        match status.wifi {
            Some(WifiLink::NotConfigured) => f.write_str("not configured")?,
            Some(WifiLink::Offline) => f.write_str("offline")?,
            Some(WifiLink::Connected { ipv4: Some(ip) }) => {
                write!(f, "{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])?;
            }
            Some(WifiLink::Connected { ipv4: None }) => f.write_str("joined, no address")?,
            None => f.write_str(UNKNOWN_TEXT)?,
        }
        f.write_str(", SD ")?;
        match status.sd_card {
            Some(SdCardState::Ready { .. }) => f.write_str("ready"),
            Some(SdCardState::Missing) => f.write_str("missing"),
            Some(SdCardState::StorageFailed) => f.write_str("storage failed"),
            Some(SdCardState::NoClock) => f.write_str("idle, no clock"),
            None => f.write_str(UNKNOWN_TEXT),
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::string::ToString;

    use super::*;
    use crate::diagnostics::{HeapUsage, SensorCount};

    #[test]
    fn nothing_reported_reads_as_unknown() {
        assert_eq!(
            Heartbeat(&DeviceStatus::unknown()).to_string(),
            "up --, heap --, sensors --, Wi-Fi --, SD --"
        );
    }

    #[test]
    fn a_healthy_device_reports_every_fact() {
        let mut status = DeviceStatus::unknown();
        status.uptime_secs = Some(125);
        status.heap = Some(HeapUsage {
            used_bytes: 512 * 1024,
            free_bytes: 7_000 * 1024,
            internal_free_bytes: 96 * 1024,
        });
        status.sensors = Some(SensorCount {
            answering: 4,
            total: 5,
        });
        status.wifi = Some(WifiLink::Connected {
            ipv4: Some([192, 168, 1, 20]),
        });
        status.sd_card = Some(SdCardState::Ready { size_bytes: 1 });
        assert_eq!(
            Heartbeat(&status).to_string(),
            "up 125 s, heap 512 KiB used 7000 KiB free, internal 96 KiB free, \
             sensors 4/5, Wi-Fi 192.168.1.20, SD ready"
        );
    }

    #[test]
    fn faults_are_named() {
        let mut status = DeviceStatus::unknown();
        status.wifi = Some(WifiLink::Offline);
        status.sd_card = Some(SdCardState::Missing);
        let line = Heartbeat(&status).to_string();
        assert!(line.contains("Wi-Fi offline"));
        assert!(line.contains("SD missing"));
    }
}
