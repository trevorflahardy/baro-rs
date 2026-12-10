//! Minimal async driver for the QMI8658 6-axis IMU (accelerometer + gyroscope).
//!
//! Register addresses, values and scale factors come from Waveshare's
//! `qmi8658c.h` / `qmi8658c.c` (`examples/esp-idf/03_I2C_QMI8658/components/
//! qmi8658c` in waveshareteam/ESP32-S3-Touch-AMOLED-1.43). The configuration
//! is that file's non-low-power `qmi8658_config_reg()`: ±8 g and ±1024 dps,
//! both at 250 Hz. Waveshare's on-demand gyro calibration (a 2.2 s blocking
//! step) is not run.

use embedded_hal_async::i2c::I2c;

/// The two I2C addresses SA0 selects. The Waveshare board answers at 0x6B.
/// Probed in this order, as `qmi8658_get_id()` does.
pub(crate) const I2C_ADDRESSES: [u8; 2] = [0x6A, 0x6B];

/// Identity register and the value every QMI8658 returns.
const REG_WHO_AM_I: u8 = 0x00;
const WHO_AM_I_VALUE: u8 = 0x05;

/// Serial interface and sensor control registers.
const REG_CTRL1: u8 = 0x02;
const REG_CTRL2: u8 = 0x03;
const REG_CTRL3: u8 = 0x04;
const REG_CTRL7: u8 = 0x08;

/// First output register: accelerometer X low byte. The accelerometer and
/// gyroscope axes follow as six little-endian `i16`s (AX..AZ, GX..GZ).
const REG_AX_L: u8 = 0x35;

/// CTRL1 base value Waveshare's `qmi8658_get_id()` writes (`0x60`), without
/// the interrupt-pin enables it ORs in (`QMI8658_INT1_ENABLE` 0x08,
/// `QMI8658_INT2_ENABLE` 0x10): this driver is polled.
const CTRL1_SERIAL_CONFIG: u8 = 0x60;

/// CTRL2: accelerometer ±8 g (`0x02 << 4`) at 250 Hz (`0x05`).
const CTRL2_ACCEL_8G_250HZ: u8 = 0x25;

/// CTRL3: gyroscope ±1024 dps (`6 << 4`) at 250 Hz (`0x05`).
const CTRL3_GYRO_1024DPS_250HZ: u8 = 0x65;

/// CTRL7 values: everything off, then accelerometer + gyroscope on.
const CTRL7_DISABLE_ALL: u8 = 0x00;
const CTRL7_ENABLE_ACCEL_GYRO: u8 = 0x03;

/// Raw counts per g at ±8 g (`ssvt_a = 1 << 12`).
const ACCEL_COUNTS_PER_G: f32 = 4096.0;

/// Raw counts per degree/second at ±1024 dps (`ssvt_g = 32`).
const GYRO_COUNTS_PER_DPS: f32 = 32.0;

/// Bytes in one accelerometer + gyroscope sample.
const SAMPLE_LEN: usize = 12;

/// Byte offset of the gyroscope block within a sample.
const GYRO_OFFSET: usize = 6;

/// Axes per vector.
const AXIS_COUNT: usize = 3;

/// Bytes per axis reading.
const AXIS_BYTES: usize = 2;

/// Failure talking to the IMU.
#[derive(Debug)]
pub enum Qmi8658Error<E> {
    /// No QMI8658 answered at either address.
    NotFound,
    /// I2C transfer failed after the chip was found.
    Bus(E),
}

/// One motion reading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionSample {
    /// Acceleration on X, Y, Z in g.
    pub acceleration_g: [f32; AXIS_COUNT],
    /// Angular rate around X, Y, Z in degrees per second.
    pub angular_rate_dps: [f32; AXIS_COUNT],
}

/// QMI8658 on a shared I2C bus.
pub struct Qmi8658<I> {
    i2c: I,
    address: u8,
}

impl<I> Qmi8658<I>
where
    I: I2c,
{
    /// Find the chip, configure both sensors and start sampling.
    pub async fn init(mut i2c: I) -> Result<Self, Qmi8658Error<I::Error>> {
        let address = find_address(&mut i2c).await.ok_or(Qmi8658Error::NotFound)?;
        let mut imu = Self { i2c, address };
        imu.configure().await.map_err(Qmi8658Error::Bus)?;
        Ok(imu)
    }

    /// The I2C address the chip answered on.
    pub fn address(&self) -> u8 {
        self.address
    }

    /// Read the latest acceleration and angular rate.
    pub async fn read(&mut self) -> Result<MotionSample, I::Error> {
        let mut raw = [0u8; SAMPLE_LEN];
        self.i2c
            .write_read(self.address, &[REG_AX_L], &mut raw)
            .await?;
        Ok(MotionSample {
            acceleration_g: scale_axes(&raw[..GYRO_OFFSET], ACCEL_COUNTS_PER_G),
            angular_rate_dps: scale_axes(&raw[GYRO_OFFSET..], GYRO_COUNTS_PER_DPS),
        })
    }

    /// Same order as Waveshare's init: disable, set ranges, then enable.
    async fn configure(&mut self) -> Result<(), I::Error> {
        self.write_register(REG_CTRL1, CTRL1_SERIAL_CONFIG).await?;
        self.write_register(REG_CTRL7, CTRL7_DISABLE_ALL).await?;
        self.write_register(REG_CTRL2, CTRL2_ACCEL_8G_250HZ).await?;
        self.write_register(REG_CTRL3, CTRL3_GYRO_1024DPS_250HZ)
            .await?;
        self.write_register(REG_CTRL7, CTRL7_ENABLE_ACCEL_GYRO)
            .await
    }

    async fn write_register(&mut self, register: u8, value: u8) -> Result<(), I::Error> {
        self.i2c.write(self.address, &[register, value]).await
    }
}

/// The first address whose WHO_AM_I register reads back as a QMI8658.
async fn find_address<I: I2c>(i2c: &mut I) -> Option<u8> {
    for address in I2C_ADDRESSES {
        let mut id = [0u8; 1];
        if i2c
            .write_read(address, &[REG_WHO_AM_I], &mut id)
            .await
            .is_ok()
            && id[0] == WHO_AM_I_VALUE
        {
            return Some(address);
        }
    }
    None
}

/// Convert three little-endian `i16` axis readings to physical units.
fn scale_axes(raw: &[u8], counts_per_unit: f32) -> [f32; AXIS_COUNT] {
    let mut axes = [0.0; AXIS_COUNT];
    let (axis_bytes, _) = raw.as_chunks::<AXIS_BYTES>();
    for (axis, bytes) in axes.iter_mut().zip(axis_bytes) {
        *axis = f32::from(i16::from_le_bytes(*bytes)) / counts_per_unit;
    }
    axes
}
