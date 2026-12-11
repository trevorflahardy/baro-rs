//! Device state for bring-up and fault finding: why the chip last reset,
//! what the last panic said, how long frames take and what is connected.
//!
//! Everything here is plain data and arithmetic. The firmware fills it from
//! the hardware, the simulator with mock values, and the diagnostics page
//! shows it.

pub mod bus_usage;
pub mod debug_command;
pub mod frame_stats;
pub mod heartbeat;
pub mod motion;
pub mod panic_record;
pub mod render_bench;
pub mod render_profile;
pub mod reset;
pub mod sensor_reads;
pub mod status;

pub use bus_usage::{AddressUsage, BusUsage, BusUsageReport, BusUsageStore, I2C_BUS_USAGE};
pub use frame_stats::{FrameReport, FrameSample, FrameSummary, FrameWindow};
pub use heartbeat::Heartbeat;
pub use motion::{MOTION_AXIS_COUNT, MotionReading};
pub use panic_record::{PANIC_MESSAGE_CAPACITY, PANIC_RECORD_MAGIC, PanicMessage, PanicText};
#[cfg(feature = "render-bench")]
pub use render_bench::RENDER_BENCH_REPORT;
pub use render_bench::{MAX_BENCH_FRAMES, RenderBenchReport, StageTiming};
pub use reset::ResetCause;
pub use sensor_reads::{
    ReadOutcome, ReadStats, ReadStatsReport, ReadTiming, SENSOR_READ_STATS, SensorChip,
    SensorReadStatsStore,
};
pub use status::{
    DEVICE_STATUS, DeviceStatus, DeviceStatusStore, EARLIEST_PLAUSIBLE_UNIX_SECS, HeapUsage,
    I2cDevicePresence, LATEST_PLAUSIBLE_UNIX_SECS, MAX_I2C_DEVICES, SdCardState, SensorCount,
    TimeFix, TimeSource, WifiLink, is_plausible_unix_time,
};
