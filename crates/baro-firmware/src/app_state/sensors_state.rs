//! Sensor management and state

#[cfg(any(
    feature = "sensor-sht40",
    feature = "sensor-scd41",
    feature = "sensor-bh1750",
    feature = "sensor-bmp388"
))]
use baro_core::async_i2c_bus::AsyncI2cDevice;
#[cfg(feature = "sensor-bh1750")]
use baro_core::sensors::{BH1750Indexed, BH1750Sensor};
#[cfg(feature = "sensor-bmp388")]
use baro_core::sensors::{BMP388Indexed, BMP388Sensor};
#[cfg(feature = "sensor-scd41")]
use baro_core::sensors::{SCD41Indexed, SCD41Sensor};
#[cfg(feature = "sensor-sht40")]
use baro_core::sensors::{SHT40Indexed, SHT40Sensor};
use baro_core::storage::{MAX_SENSORS, MISSING_READING};
use log::error;

use crate::board::I2cBus;

/// Container for all sensor instances
///
/// Every sensor sits on the one shared I2C bus at its own address, so a
/// reading is just "lock the bus, talk to the device". Each sensor is wrapped
/// in an `IndexedSensor`, which fixes at compile time where its values land
/// in the values array.
pub struct SensorsState {
    // Unused only when the firmware is built with every sensor feature off.
    #[cfg_attr(
        not(any(
            feature = "sensor-sht40",
            feature = "sensor-scd41",
            feature = "sensor-bh1750",
            feature = "sensor-bmp388"
        )),
        allow(dead_code)
    )]
    bus: &'static I2cBus,
}

impl SensorsState {
    /// Create a new sensors state container on the shared bus.
    ///
    /// Sensor drivers are created on demand for each read cycle.
    pub fn new(bus: &'static I2cBus) -> Self {
        Self { bus }
    }

    /// Read all sensors into a fresh values array
    ///
    /// Sensors are read in sequence and store their results at their
    /// designated indices. Every slot starts as [`MISSING_READING`]; a failing
    /// or absent sensor is logged and leaves its slots missing, and never
    /// prevents the others from being read. The array is rebuilt each cycle,
    /// so a sensor that recovers reports values again on its next read.
    pub async fn read_all(&mut self) -> [i32; MAX_SENSORS] {
        let mut values = [MISSING_READING; MAX_SENSORS];

        #[cfg(feature = "sensor-sht40")]
        {
            let mut sht40 = SHT40Indexed::from(SHT40Sensor::new(AsyncI2cDevice::new(self.bus)));
            if let Err(e) = sht40.read_into(&mut values).await {
                error!("SHT40 read failed (non-fatal): {}", e);
            }
        }

        #[cfg(feature = "sensor-scd41")]
        {
            let mut scd41 = SCD41Indexed::from(SCD41Sensor::new(AsyncI2cDevice::new(self.bus)));
            if let Err(e) = scd41.read_into(&mut values).await {
                error!("SCD41 read failed (non-fatal): {}", e);
            }
        }

        #[cfg(feature = "sensor-bh1750")]
        {
            let mut bh1750 = BH1750Indexed::from(BH1750Sensor::new(AsyncI2cDevice::new(self.bus)));
            if let Err(e) = bh1750.read_into(&mut values).await {
                error!("BH1750 read failed (non-fatal): {}", e);
            }
        }

        #[cfg(feature = "sensor-bmp388")]
        {
            let mut bmp388 = BMP388Indexed::from(BMP388Sensor::new(AsyncI2cDevice::new(self.bus)));
            if let Err(e) = bmp388.read_into(&mut values).await {
                error!("BMP388 read failed (non-fatal): {}", e);
            }
        }

        values
    }
}
