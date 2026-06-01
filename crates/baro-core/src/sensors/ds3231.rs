//! DS3231 real-time-clock integration.
//!
//! Unlike the other devices in this module, the DS3231 is not a sampling
//! sensor: it is a battery-backed real-time clock used purely as a *persistent
//! time source*. When WiFi is available the clock is set from NTP; on every
//! boot it is read back so the device can keep timestamping sensor data across
//! power cycles even when offline.
//!
//! It is wired to TCA9548A mux channel [`RTC_MUX_CHANNEL`]; callers must route the
//! mux to that channel (e.g. via the mux `channel()` proxy) before invoking any
//! method here.

use chrono::DateTime;
use ds3231_embedded::Error as Ds3231Error;
use ds3231_embedded::r#async::Ds3231Async;
use embedded_hal_async::i2c::I2c;

use super::SensorError;

/// I2C multiplexer channel the DS3231 is connected to.
pub const RTC_MUX_CHANNEL: u8 = 4;

/// Name used in [`SensorError`] values originating from the RTC.
const RTC_NAME: &str = "DS3231";

/// A DS3231 used as a persistent Unix-time source.
///
/// Wraps the async driver and exposes only the whole-value time operations the
/// firmware needs, translating the driver's errors into the project-wide
/// [`SensorError`] so they flow through the same error plumbing as the sensors.
pub struct Ds3231Rtc<I> {
    inner: Ds3231Async<I>,
}

impl<I: I2c> Ds3231Rtc<I> {
    /// Create the RTC wrapper, reading the control register to confirm the
    /// device responds. The mux must already be routed to [`RTC_MUX_CHANNEL`].
    pub async fn new(i2c: I) -> Result<Self, SensorError> {
        let inner = Ds3231Async::new(i2c)
            .await
            .map_err(|e| map_err("init", e))?;
        Ok(Self { inner })
    }

    /// Read the stored time as a Unix timestamp (seconds since 1970-01-01 UTC).
    ///
    /// Returns `Ok(None)` when the oscillator-stop flag is set, meaning the
    /// clock has never been set (or lost its backup power) and its time must
    /// not be trusted. Callers treat that as "time unknown".
    pub async fn read_unix(&mut self) -> Result<Option<u32>, SensorError> {
        if self
            .inner
            .has_been_stopped()
            .await
            .map_err(|e| map_err("status", e))?
        {
            return Ok(None);
        }
        let datetime = self
            .inner
            .datetime()
            .await
            .map_err(|e| map_err("datetime", e))?;
        Ok(Some(datetime.and_utc().timestamp() as u32))
    }

    /// Write a Unix timestamp to the clock, marking the time as valid again
    /// (this also clears the oscillator-stop flag).
    pub async fn set_unix(&mut self, unix_time: u32) -> Result<(), SensorError> {
        let datetime = DateTime::from_timestamp(unix_time as i64, 0)
            .map(|dt| dt.naive_utc())
            .ok_or(SensorError::InvalidState {
                sensor: RTC_NAME,
                reason: "unix timestamp out of representable range",
            })?;
        self.inner
            .set_datetime(&datetime)
            .await
            .map_err(|e| map_err("set-datetime", e))
    }
}

/// Translate a DS3231 driver error into the project-wide [`SensorError`].
fn map_err<E>(op: &'static str, error: Ds3231Error<E>) -> SensorError
where
    E: embedded_hal::i2c::Error,
{
    match error {
        Ds3231Error::Comm(inner) => SensorError::read(RTC_NAME, op, &inner),
        Ds3231Error::InvalidInputData => SensorError::InvalidState {
            sensor: RTC_NAME,
            reason: "invalid input data",
        },
        Ds3231Error::InvalidDeviceState => SensorError::InvalidState {
            sensor: RTC_NAME,
            reason: "invalid device state",
        },
    }
}
