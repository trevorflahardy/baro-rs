//! Logs how the shared I2C bus and the sensors' reads went since the last
//! report: one line for the bus (busy time and transfers per device) and
//! one per sensor (reads, gaps between starts, lateness, read time).

use baro_core::diagnostics::{
    BusUsageReport, I2C_BUS_USAGE, ReadStatsReport, SENSOR_READ_STATS, SensorChip,
};
use embassy_time::{Duration, Instant, Timer};
use log::info;

use crate::i2c_scan::DEVICE_GROUPS;

/// Pause between the report's lines. Written at once they overflow the RTT
/// log buffer and the last lines are lost before the probe reads them.
const LINE_SPACING: Duration = Duration::from_millis(50);

/// Logs a report of the window since the one before.
pub struct BusReporter {
    /// `None` until the first call of [`Self::log`] opens the first window.
    window_start: Option<Instant>,
}

impl BusReporter {
    pub const fn new() -> Self {
        Self { window_start: None }
    }

    /// Log the window that ends now, and start the next. The first call
    /// logs nothing and only starts a window: what was counted before it is
    /// the boot scan, which probes every address, over no known time.
    pub async fn log(&mut self) {
        let now = Instant::now();
        let usage = I2C_BUS_USAGE.take();
        let stats = SENSOR_READ_STATS.take();
        let Some(window_start) = self.window_start.replace(now) else {
            return;
        };
        let window = now.saturating_duration_since(window_start);

        info!(
            "I2C bus: {}",
            BusUsageReport {
                usage: &usage,
                window,
                device_groups: &DEVICE_GROUPS,
            }
        );
        for (chip, stats) in SensorChip::ALL.iter().zip(stats.iter()) {
            Timer::after(LINE_SPACING).await;
            info!("Sensor reads: {}", ReadStatsReport { chip: *chip, stats });
        }
    }
}

impl Default for BusReporter {
    fn default() -> Self {
        Self::new()
    }
}
