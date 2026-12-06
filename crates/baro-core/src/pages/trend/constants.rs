//! Constants for the trend page.
//!
//! Lengths ending in `_REF_PX` are given for the reference panel (the 466 px
//! AMOLED) and scaled to the panel in use by `Look::px`.

/// Most samples a trend page keeps (and so plots) at once.
pub(super) const MAX_DATA_POINTS: usize = 360;

/// The plotted window grows in steps of this size until the data collected
/// fills the page's nominal window, so a fresh device does not show a sliver
/// of line in an empty graph.
pub(super) const WINDOW_GROWTH_CHUNK_SECS: u32 = 300;

/// A sample: Unix timestamp and the stored value, `None` when the sensor
/// had no reading.
pub(super) type DataPoint = (u32, Option<i32>);

/// Rows of the page, as distances from the top of the reference panel.
pub(super) struct Layout {
    /// Window and verdict line under the title.
    pub(super) subtitle_ref_px: u32,
    /// Centre of the current value.
    pub(super) value_ref_px: u32,
    pub(super) plot_top_ref_px: u32,
    pub(super) plot_bottom_ref_px: u32,
    /// Centre of the window switch under the plot.
    pub(super) time_labels_ref_px: u32,
    pub(super) stat_labels_ref_px: u32,
    pub(super) stat_values_ref_px: u32,
    /// Distance between the centres of neighbouring statistics.
    pub(super) stat_column_pitch_ref_px: u32,
}

pub(super) const LAYOUT: Layout = Layout {
    subtitle_ref_px: 100,
    value_ref_px: 152,
    plot_top_ref_px: 200,
    plot_bottom_ref_px: 308,
    time_labels_ref_px: 332,
    stat_labels_ref_px: 368,
    stat_values_ref_px: 400,
    stat_column_pitch_ref_px: 104,
};

/// Clear space between the plot and the edge of the glass.
pub(super) const PLOT_SIDE_MARGIN_REF_PX: u32 = 26;

/// Tallest capitals the current value may have.
pub(super) const VALUE_CAP_HEIGHT_REF_PX: u32 = 50;
/// Space between the current value and its unit.
pub(super) const VALUE_UNIT_GAP_REF_PX: u32 = 8;

/// Width of the graph line.
pub(super) const STROKE_REF_PX: u32 = 5;
pub(super) const MIN_STROKE_PX: u32 = 2;
/// Opacity of the fill directly under the top of the plot; it fades to
/// nothing at the bottom.
pub(super) const FILL_TOP_ALPHA: u8 = 96;
/// Black ring around the dot on the newest reading, lifting it off the line.
pub(super) const NOW_DOT_HALO_PX: u32 = 3;

/// Hairlines across the plot: top, middle, bottom.
pub(super) const GUIDE_LINE_COUNT: u32 = 3;

/// Written before the window under the plot: "Last 30m".
pub(super) const WINDOW_PREFIX: &str = "Last ";
/// Height of the window chevrons relative to the caption's cap height.
pub(super) const SWITCH_CHEVRON_CAPS_NUMERATOR: i32 = 3;
pub(super) const SWITCH_CHEVRON_CAPS_DENOMINATOR: i32 = 2;
