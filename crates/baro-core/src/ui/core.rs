// src/ui/core.rs
//! Core UI traits and types for the Baro UI system

extern crate alloc;
use alloc::boxed::Box;

use crate::config::{DeviceConfig, HomePageMode, TemperatureUnit};
use crate::sensors::SensorType;
use crate::storage::RawSample;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

/// Represents a 2D touch point on the display
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchPoint {
    pub x: u16,
    pub y: u16,
}

impl TouchPoint {
    pub fn new(x: u16, y: u16) -> Self {
        Self { x, y }
    }

    pub fn to_point(&self) -> Point {
        Point::new(self.x as i32, self.y as i32)
    }
}

/// Touch events that can occur on the UI
#[derive(Debug, Clone, Copy)]
pub enum TouchEvent {
    /// Initial touch press at a point
    Press(TouchPoint),
    /// Touch drag to a new point
    Drag(TouchPoint),
    /// Touch released at a point
    Release(TouchPoint),
}

/// Result from handling a touch event
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TouchResult {
    /// Event was handled by this element
    Handled,
    /// Event was not handled, pass to next element
    NotHandled,
    /// Event triggered an action
    Action(Action),
}

/// Actions that UI elements can trigger
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// Navigate to a specific page
    NavigateToPage(PageId),
    /// Go back to previous page
    GoBack,
    /// Toggle a setting
    ToggleSetting(u8),
    /// Refresh data display
    RefreshData,
    /// Custom action with ID
    Custom(u16),
    /// Update the home page mode (Outdoor vs Home)
    UpdateHomePageMode(HomePageMode),
    /// Update the temperature display unit (Celsius vs Fahrenheit)
    UpdateTemperatureUnit(TemperatureUnit),
}

/// Page identifier for navigation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageId {
    Home,
    /// Single-sensor dial home page for compact and round displays
    HomeDial,
    /// 2x2 mini-graph grid home page (stationary indoor mode)
    HomeGrid,
    Settings,
    /// Display settings sub-page (home page mode selector)
    DisplaySettings,
    /// Monitor page (live sensor feed + storage log, formerly Settings)
    Monitor,
    Graphs,
    TrendPage,
    TrendTemperature,
    TrendHumidity,
    TrendCo2,
    TrendLux,
    TrendPressure,
    /// Combined WiFi status page (connecting + error states)
    WifiStatus,
}

/// Dirty region tracking for efficient rendering
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DirtyRegion {
    pub bounds: Rectangle,
    pub is_dirty: bool,
}

impl DirtyRegion {
    pub fn new(bounds: Rectangle) -> Self {
        Self {
            bounds,
            is_dirty: true,
        }
    }

    pub fn mark_dirty(&mut self) {
        self.is_dirty = true;
    }

    pub fn mark_clean(&mut self) {
        self.is_dirty = false;
    }

    pub fn is_dirty(&self) -> bool {
        self.is_dirty
    }

    /// Expand this dirty region to include another region
    pub fn expand_to_include(&mut self, other: Rectangle) {
        if !self.is_dirty {
            self.bounds = other;
            self.is_dirty = true;
        } else {
            // Calculate the bounding box that includes both rectangles
            let min_x = self.bounds.top_left.x.min(other.top_left.x);
            let min_y = self.bounds.top_left.y.min(other.top_left.y);

            let max_x = (self.bounds.top_left.x + self.bounds.size.width as i32)
                .max(other.top_left.x + other.size.width as i32);
            let max_y = (self.bounds.top_left.y + self.bounds.size.height as i32)
                .max(other.top_left.y + other.size.height as i32);

            self.bounds = Rectangle::new(
                Point::new(min_x, min_y),
                Size::new((max_x - min_x) as u32, (max_y - min_y) as u32),
            );
        }
    }
}

/// Trait for calculating intrinsic content size.
///
/// This trait enables SwiftUI-like automatic sizing where views can report
/// their ideal dimensions based on content, rather than requiring explicit
/// bounds upfront.
pub trait IntrinsicSize {
    /// Calculate the intrinsic (ideal) size for this element's content.
    ///
    /// The returned size represents the ideal dimensions the element would
    /// prefer, though layout containers may propose different sizes.
    fn intrinsic_size(&self) -> Size;
}

impl<const N: usize> IntrinsicSize for crate::ui::layouts::Container<N> {
    fn intrinsic_size(&self) -> Size {
        // For now, return current bounds size.
        // A full implementation would calculate based on children.
        self.bounds().size
    }
}

/// Trait for any UI element that can be drawn
pub trait Drawable {
    /// Draw the element to the display within the given bounds
    fn draw<D: DrawTarget<Color = embedded_graphics::pixelcolor::Rgb565>>(
        &self,
        display: &mut D,
    ) -> Result<(), D::Error>;

    /// Get the bounds of this drawable element
    fn bounds(&self) -> Rectangle;

    /// Check if this element needs to be redrawn
    fn is_dirty(&self) -> bool;

    /// Mark this element as clean (already drawn)
    fn mark_clean(&mut self);

    /// Mark this element as dirty (needs redraw)
    fn mark_dirty(&mut self);

    /// Get the dirty region for partial updates
    fn dirty_region(&self) -> Option<DirtyRegion> {
        if self.is_dirty() {
            Some(DirtyRegion::new(self.bounds()))
        } else {
            None
        }
    }
}

/// Trait for UI elements that respond to touch events
pub trait Touchable {
    /// Check if a point is within this element's bounds
    fn contains_point(&self, point: TouchPoint) -> bool;

    /// Handle a touch event, returns result indicating if handled and any action
    fn handle_touch(&mut self, event: TouchEvent) -> TouchResult;
}

/// Combined trait for interactive drawable elements
pub trait Interactive: Drawable + Touchable {}

/// Implement Interactive for any type that implements both Drawable and Touchable
impl<T: Drawable + Touchable> Interactive for T {}

/// Events that pages can subscribe to for updates
#[derive(Debug, Clone)]
pub enum PageEvent {
    /// Sensor data updated
    SensorUpdate(SensorData),
    /// Storage event (rollup, sample, etc.)
    StorageEvent(StorageEvent),
    /// Raw rollup event from accumulator (for trend pages)
    /// Boxed to reduce enum size since RollupEvent is large (260 bytes)
    RollupEvent(Box<crate::storage::accumulator::RollupEvent>),
    /// System event
    SystemEvent(SystemEvent),
    /// Device configuration changed (temperature unit, home page mode, etc.)
    ConfigChanged(DeviceConfig),
    /// Battery state changed; `None` means no battery is connected.
    BatteryUpdate(Option<crate::power::BatteryStatus>),
}

/// Sensor data for event system
///
/// Each reading is in its display unit, or `None` when the sensor delivered
/// no valid reading for this sample.
#[derive(Debug, Clone, Copy)]
pub struct SensorData {
    pub temperature: Option<f32>,
    pub humidity: Option<f32>,
    pub co2: Option<f32>,
    pub lux: Option<f32>,
    pub pressure: Option<f32>,
    pub timestamp: u64,
}

impl SensorData {
    /// Live readings from a raw sample, converted to display units; missing
    /// slots stay `None`.
    pub fn from_raw_sample(sample: &RawSample) -> Self {
        let read = |sensor: SensorType| {
            sample
                .value(sensor.index())
                .map(|stored| sensor.display_value_from_stored(stored))
        };
        Self {
            temperature: read(SensorType::Temperature),
            humidity: read(SensorType::Humidity),
            co2: read(SensorType::Co2),
            lux: read(SensorType::Lux),
            pressure: read(SensorType::Pressure),
            timestamp: u64::from(sample.timestamp),
        }
    }
}

/// Storage events for live monitoring
#[derive(Debug, Clone)]
pub enum StorageEvent {
    RawSample {
        sensor: &'static str,
        value: f32,
        timestamp: u64,
    },
    Rollup {
        interval: &'static str,
        count: usize,
        timestamp: u64,
    },
}

/// System events
#[derive(Debug, Clone)]
pub enum SystemEvent {
    LowMemory,
    NetworkConnected,
    NetworkDisconnected,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::{CO2, PRESSURE, TEMPERATURE};
    use crate::storage::{MAX_SENSORS, MISSING_READING};

    #[test]
    fn missing_slots_become_none_and_present_ones_convert() {
        let mut values = [MISSING_READING; MAX_SENSORS];
        values[TEMPERATURE] = 21_500;
        values[PRESSURE] = 101_325_000;
        values[CO2] = MISSING_READING;
        let data = SensorData::from_raw_sample(&RawSample::new(42, &values));

        assert_eq!(data.temperature, Some(21.5));
        assert_eq!(data.co2, None);
        assert_eq!(data.humidity, None);
        let pressure = data.pressure.expect("pressure is present");
        assert!((pressure - 1013.25).abs() < 0.01, "{pressure}");
        assert_eq!(data.timestamp, 42);
    }
}
