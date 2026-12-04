//! Minimal async driver for the CST816S capacitive touch controller.
//!
//! The CST816S sits behind the 1.28" round GC9A01 touch modules. Only what the
//! UI needs is implemented: reset, keep the chip awake, and read the single
//! touch point it reports.
//!
//! The controller goes to sleep when idle and stops acknowledging I2C until it
//! is touched again. Auto-sleep is disabled at init, but a NACK is still
//! treated as "no touch" so a module without a touch panel fitted (or one that
//! slept anyway) never floods the log.

use baro_core::ui::TouchPoint;
use embassy_time::{Duration, Timer};
use embedded_hal::digital::OutputPin;
use embedded_hal_async::i2c::I2c;

use crate::touch::TouchInput;

/// Fixed 7-bit I2C address of the CST816S.
const I2C_ADDRESS: u8 = 0x15;

/// First register of the touch report (gesture id); the report runs through
/// the finger count and the 12-bit X / Y coordinates.
const REG_TOUCH_REPORT: u8 = 0x01;

/// Chip id register.
const REG_CHIP_ID: u8 = 0xA7;

/// Auto-sleep control register; any non-zero value keeps the chip awake.
const REG_DISABLE_AUTO_SLEEP: u8 = 0xFE;

/// Value written to [`REG_DISABLE_AUTO_SLEEP`] to keep the chip awake.
const DISABLE_AUTO_SLEEP: u8 = 0x01;

/// Length of the touch report starting at [`REG_TOUCH_REPORT`].
const TOUCH_REPORT_LEN: usize = 6;

/// Offsets into the touch report.
const REPORT_FINGER_COUNT: usize = 1;
const REPORT_X_HIGH: usize = 2;
const REPORT_X_LOW: usize = 3;
const REPORT_Y_HIGH: usize = 4;
const REPORT_Y_LOW: usize = 5;

/// The high coordinate bytes carry event flags in their upper nibble.
const COORDINATE_HIGH_MASK: u8 = 0x0F;

/// How long reset is held low, and how long the chip needs to boot after.
const RESET_LOW_MS: u64 = 10;
const RESET_BOOT_MS: u64 = 50;

/// CST816S touch controller on a shared I2C bus.
pub struct Cst816s<I, RST> {
    i2c: I,
    reset: RST,
}

impl<I, RST> Cst816s<I, RST>
where
    I: I2c,
    RST: OutputPin,
{
    pub fn new(i2c: I, reset: RST) -> Self {
        Self { i2c, reset }
    }

    /// Reset the controller and keep it awake.
    ///
    /// Returns the chip id, or `None` when no controller answered (a display
    /// module without touch is a supported configuration).
    pub async fn init(&mut self) -> Option<u8> {
        // Pin errors are infallible on every supported HAL; if the reset line
        // could not be driven the chip id read below reports the absence.
        let _ = self.reset.set_low();
        Timer::after(Duration::from_millis(RESET_LOW_MS)).await;
        let _ = self.reset.set_high();
        Timer::after(Duration::from_millis(RESET_BOOT_MS)).await;

        let mut chip_id = [0u8; 1];
        self.i2c
            .write_read(I2C_ADDRESS, &[REG_CHIP_ID], &mut chip_id)
            .await
            .ok()?;
        self.i2c
            .write(I2C_ADDRESS, &[REG_DISABLE_AUTO_SLEEP, DISABLE_AUTO_SLEEP])
            .await
            .ok()?;
        Some(chip_id[0])
    }
}

impl<I, RST> TouchInput for Cst816s<I, RST>
where
    I: I2c,
    RST: OutputPin,
{
    type Error = core::convert::Infallible;

    async fn poll(&mut self) -> Result<Option<TouchPoint>, Self::Error> {
        let mut report = [0u8; TOUCH_REPORT_LEN];
        if self
            .i2c
            .write_read(I2C_ADDRESS, &[REG_TOUCH_REPORT], &mut report)
            .await
            .is_err()
        {
            // Asleep or not fitted: indistinguishable from "not touched".
            return Ok(None);
        }
        Ok(parse_report(&report))
    }
}

/// Decode a touch report into the touched point, if a finger is down.
fn parse_report(report: &[u8; TOUCH_REPORT_LEN]) -> Option<TouchPoint> {
    if report[REPORT_FINGER_COUNT] == 0 {
        return None;
    }
    let x = u16::from(report[REPORT_X_HIGH] & COORDINATE_HIGH_MASK) << 8
        | u16::from(report[REPORT_X_LOW]);
    let y = u16::from(report[REPORT_Y_HIGH] & COORDINATE_HIGH_MASK) << 8
        | u16::from(report[REPORT_Y_LOW]);
    Some(TouchPoint { x, y })
}
