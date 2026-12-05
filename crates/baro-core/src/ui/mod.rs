//! Baro UI kit.
//!
//! Pages draw themselves onto a [`gfx::Canvas`] with anti-aliased text and
//! shapes, laid out relative to a `DisplayProfile`.
//!
//! - [`core`]: actions, events and touch types shared by every page
//! - [`gfx`]: rendering primitives (fonts, shapes, charts, blending)
//! - [`kit`]: the shared look (type scale, scaling from the reference panel)
//!   and the pieces pages have in common: header, chip, pager, chevrons
//! - [`layouts`]: scrolling viewport
//! - [`reading`]: how a sensor reading is written, including a missing one
//! - [`styling`]: palette, type scale and container styles

pub mod core;
pub mod gfx;
pub mod kit;
pub mod layouts;
pub mod reading;
pub mod styling;

// Re-export commonly used items.
pub use crate::config::{HomePageMode, TemperatureUnit};
pub use crate::display_profile::{DisplayProfile, DisplayShape, SizeClass};
pub use core::{
    Action, DirtyRegion, Drawable, Interactive, PageEvent, PageId, SensorData, StorageEvent,
    SystemEvent, TouchEvent, TouchPoint, TouchResult, Touchable,
};
pub use layouts::{ScrollDirection, ScrollableContainer};
pub use reading::{MISSING_READING_TEXT, write_reading};
pub use styling::{
    BorderRadius, ButtonVariant, ColorPalette, FONT_6X10_CHAR_HEIGHT_PX, FONT_6X10_CHAR_WIDTH_PX,
    FONT_6X10_LINE_HEIGHT_PX, FONT_10X20_CHAR_HEIGHT_PX, Padding, Spacing, Style, Theme, WHITE,
};
