//! Minimal async driver for the FT3168 capacitive touch controller.
//!
//! Register use follows Waveshare's `FT3168.cpp`
//! (`examples/arduino/examples/07_LVGL_Test` in
//! waveshareteam/ESP32-S3-Touch-AMOLED-1.43): switch to normal mode once, then
//! poll the touch count and the first point's coordinates.
//!
//! The controller is polled over I2C. Waveshare's examples do not use its
//! interrupt or reset lines; on that board reset is shared with the display's.
//! A failed read is reported as "no touch" so a missing or unresponsive
//! controller cannot flood the log at the poll rate.
//!
//! # Touch on the main board (`hardware/`)
//!
//! A bare panel brings its own touch controller, which need not be an FT3168
//! (the candidate panel lists a CST820). That controller gets its own driver
//! implementing [`crate::touch::TouchInput`]; nothing above the board module
//! changes. Confirm its I2C address, its coordinate origin and whether it has
//! a reset line separate from the panel's before wiring it.

use baro_core::ui::TouchPoint;
use embedded_hal_async::i2c::I2c;

use crate::touch::TouchInput;

/// Fixed 7-bit I2C address of the FT3168.
pub(crate) const I2C_ADDRESS: u8 = 0x38;

/// Device mode register; writing [`DEVICE_MODE_NORMAL`] selects normal operation.
const REG_DEVICE_MODE: u8 = 0x00;

/// Value of [`REG_DEVICE_MODE`] for normal (working) mode.
const DEVICE_MODE_NORMAL: u8 = 0x00;

/// Number of fingers currently on the panel.
const REG_TOUCH_COUNT: u8 = 0x02;

/// First point's coordinates: X high, X low, Y high, Y low.
const REG_POINT1_COORDINATES: u8 = 0x03;

/// Length of the coordinate block at [`REG_POINT1_COORDINATES`].
const POINT_REPORT_LEN: usize = 4;

/// Offsets into the coordinate block.
const REPORT_X_HIGH: usize = 0;
const REPORT_X_LOW: usize = 1;
const REPORT_Y_HIGH: usize = 2;
const REPORT_Y_LOW: usize = 3;

/// The high coordinate bytes carry event flags in their upper nibble.
const COORDINATE_HIGH_MASK: u8 = 0x0F;

/// FT3168 touch controller on a shared I2C bus.
pub struct Ft3168<I> {
    i2c: I,
    /// Largest valid coordinate; reports beyond it are clamped, as
    /// Waveshare's example does.
    max_coordinate: u16,
}

impl<I> Ft3168<I>
where
    I: I2c,
{
    /// `panel_side_px` is the side of the (square) touch panel.
    pub fn new(i2c: I, panel_side_px: u16) -> Self {
        Self {
            i2c,
            max_coordinate: panel_side_px.saturating_sub(1),
        }
    }

    /// Put the controller into normal mode.
    pub async fn init(&mut self) -> Result<(), I::Error> {
        self.i2c
            .write(I2C_ADDRESS, &[REG_DEVICE_MODE, DEVICE_MODE_NORMAL])
            .await
    }

    async fn touch_count(&mut self) -> Result<u8, I::Error> {
        let mut count = [0u8; 1];
        self.i2c
            .write_read(I2C_ADDRESS, &[REG_TOUCH_COUNT], &mut count)
            .await?;
        Ok(count[0])
    }

    async fn first_point(&mut self) -> Result<TouchPoint, I::Error> {
        let mut report = [0u8; POINT_REPORT_LEN];
        self.i2c
            .write_read(I2C_ADDRESS, &[REG_POINT1_COORDINATES], &mut report)
            .await?;
        let (x, y) = parse_point(&report);
        Ok(TouchPoint {
            x: x.min(self.max_coordinate),
            y: y.min(self.max_coordinate),
        })
    }
}

impl<I> TouchInput for Ft3168<I>
where
    I: I2c,
{
    type Error = core::convert::Infallible;

    async fn poll(&mut self) -> Result<Option<TouchPoint>, Self::Error> {
        match self.touch_count().await {
            Ok(0) | Err(_) => Ok(None),
            Ok(_) => Ok(self.first_point().await.ok()),
        }
    }
}

/// Decode the 12-bit X / Y coordinates of one point.
fn parse_point(report: &[u8; POINT_REPORT_LEN]) -> (u16, u16) {
    let x = u16::from(report[REPORT_X_HIGH] & COORDINATE_HIGH_MASK) << 8
        | u16::from(report[REPORT_X_LOW]);
    let y = u16::from(report[REPORT_Y_HIGH] & COORDINATE_HIGH_MASK) << 8
        | u16::from(report[REPORT_Y_LOW]);
    (x, y)
}
