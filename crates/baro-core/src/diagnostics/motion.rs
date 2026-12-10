//! What the inertial measurement unit reports: how the device is held and
//! how it is turning.

/// Axes of a motion reading: X, Y, Z.
pub const MOTION_AXIS_COUNT: usize = 3;

/// One reading of the accelerometer and the gyroscope, as the chip reports
/// it: no offset is taken out, so a device at rest shows gravity on the
/// accelerometer and the gyroscope's own zero error.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionReading {
    /// Acceleration along X, Y, Z in g.
    pub acceleration_g: [f32; MOTION_AXIS_COUNT],
    /// Angular rate around X, Y, Z in degrees per second.
    pub angular_rate_dps: [f32; MOTION_AXIS_COUNT],
}
