use crate::sensors::{InitStep, SensorError, SensorReadings};

use super::Sensor;
use embedded_hal_async::i2c::I2c;
use log::{error, info};
use scd41_embedded::r#async::Scd41Async;

const CO2_MEASUREMENT_INTERVAL_MS: u32 = 5000;

/// Stored fixed-point steps per ppm: like every reading but pressure, CO2 is
/// stored in milli-units.
const MILLI_PPM_PER_PPM: i32 = 1_000;

/// Typed readings from the SCD41 sensor.
/// This provides named access to sensor values and ensures type safety.
pub struct SCD41Readings {
    pub co2_milli_ppm: i32,
}

impl SCD41Readings {
    /// The sensor reports whole ppm.
    fn from_ppm(co2_ppm: u16) -> Self {
        Self {
            co2_milli_ppm: i32::from(co2_ppm) * MILLI_PPM_PER_PPM,
        }
    }
}

impl SensorReadings<1> for SCD41Readings {
    fn to_array(self) -> [i32; 1] {
        [self.co2_milli_ppm]
    }
}

pub struct SCD41Sensor<I> {
    sensor: Scd41Async<I, embassy_time::Delay>,
    calibrated: bool,
}

impl<I: I2c> SCD41Sensor<I> {
    pub fn new(i2c: I) -> Self {
        Self {
            sensor: Scd41Async::<I, embassy_time::Delay>::new(i2c, embassy_time::Delay),
            calibrated: false,
        }
    }

    /// Perform calibration and start periodic measurement.
    /// This should be called once during initialization.
    async fn initialize(&mut self) -> Result<(), SensorError> {
        // Enable automatic self-calibration (ASC)
        // ASC continuously calibrates the sensor over time (requires 7 days of operation)
        self.sensor
            .set_automatic_self_calibration(true)
            .await
            .map_err(|e| {
                error!("SCD41 set_automatic_self_calibration failed: {:?}", e);
                SensorError::init("SCD41", InitStep::Config, &e)
            })?;

        info!("SCD41: Automatic self-calibration enabled");

        self.calibrated = true;

        Ok(())
    }
}

// Implementation for actual I2c devices
impl<I: I2c> Sensor<1> for SCD41Sensor<I> {
    type Readings = SCD41Readings;

    async fn read(&mut self) -> Result<SCD41Readings, super::SensorError> {
        // Initialize sensor on first read
        if !self.calibrated {
            self.initialize().await?;
        }

        self.sensor.measure_single_shot().await.map_err(|e| {
            error!("SCD41 single shot measurement failed: {:?}", e);
            SensorError::read("SCD41", "measure_single_shot", &e)
        })?;

        // Wait for 5s to allow measurement to complete
        embassy_time::Timer::after_millis(CO2_MEASUREMENT_INTERVAL_MS as u64).await;

        // While the sensor data is not ready, continue waiting for it, max of 5 times.
        // If we exceed this, return a timeout error.
        let mut attempts = 0;
        while (!self.sensor.data_ready().await.map_err(|e| {
            error!("SCD41 data_ready check failed: {:?}", e);
            SensorError::read("SCD41", "data_ready", &e)
        })?) && attempts < 5
        {
            embassy_time::Timer::after_millis(1000).await;
            attempts += 1;
        }

        if attempts >= 5 {
            error!("SCD41 data not ready after multiple attempts");
            return Err(SensorError::Timeout {
                sensor: "SCD41",
                op: "data_ready",
            });
        }

        // Read measurement
        let measurement = self.sensor.measurement().await.map_err(|e| {
            error!("SCD41 measurement read failed: {:?}", e);
            SensorError::read("SCD41", "measurement", &e)
        })?;

        Ok(SCD41Readings::from_ppm(measurement.co2_ppm))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::SensorType;

    #[test]
    fn a_reading_is_stored_in_the_scale_the_display_converts_from() {
        let [stored] = SCD41Readings::from_ppm(764).to_array();
        assert_eq!(stored, 764_000);
        assert_eq!(SensorType::Co2.display_value_from_stored(stored), 764.0);
    }
}
