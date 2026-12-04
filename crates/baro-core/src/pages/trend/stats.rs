//! Statistics calculations for trend data

/// Statistics for a time window
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct TrendStats {
    /// Average value in stored fixed-point units
    pub(super) avg: i32,
    /// Minimum value in stored fixed-point units
    pub(super) min: i32,
    /// Maximum value in stored fixed-point units
    pub(super) max: i32,
    /// Number of samples
    pub(super) count: usize,
}
