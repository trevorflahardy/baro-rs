//! Simulator state shared by the interactive window and headless screenshots.
//!
//! Mirrors what the firmware's `DisplayManager` does around a page: build it
//! through [`PageWrapper::create`], load trend history, hand it the current
//! configuration and battery state, and react to the actions it returns.

use std::fmt;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics_simulator::SimulatorDisplay;
use log::{info, warn};

use baro_core::config::{DeviceConfig, HomePageMode, TemperatureUnit};
use baro_core::display_profile::DisplayProfile;
use baro_core::framebuffer::FrameBuffer;
use baro_core::pages::{Page, PageContext, PageWrapper, trend_page_spec};
use baro_core::power::BatteryStatus;
use baro_core::sensor_store::SensorDataStore;
use baro_core::storage::TimeWindow;
use baro_core::ui::{Action, PageEvent, PageId};

use crate::bezel::apply_bezel_mask;
use crate::mock::{MockSensorGenerator, SensorFaults, mock_battery};

/// Spacing of the synthetic history loaded into trend pages, in seconds.
const HISTORY_SAMPLE_INTERVAL_SECS: u32 = 10;

/// Readings pushed into the sensor store at start-up so sparklines and the
/// monitor log have something to show immediately.
const WARM_UP_SAMPLE_COUNT: u32 = 60;

/// Simulated seconds between warm-up readings.
const WARM_UP_STEP_SECS: u64 = 10;

/// Errors that stop the simulator.
#[derive(Debug)]
pub enum SimulatorError {
    /// The factory has no page for an id the simulator relies on.
    PageUnavailable(PageId),
    /// A screenshot could not be written.
    Screenshot(String),
}

impl fmt::Display for SimulatorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PageUnavailable(id) => write!(f, "no page available for {id:?}"),
            Self::Screenshot(message) => write!(f, "screenshot failed: {message}"),
        }
    }
}

/// Everything the simulator keeps between frames.
pub struct Simulator {
    profile: DisplayProfile,
    home_page_mode: HomePageMode,
    temperature_unit: TemperatureUnit,
    sensor_store: SensorDataStore,
    sensor_gen: MockSensorGenerator,
    battery: Option<BatteryStatus>,
    page: PageWrapper,
    /// Pages draw here, as on the device, and the result is copied out.
    framebuffer: FrameBuffer,
}

impl Simulator {
    /// Start on the home page with the mock clock at `start_epoch_secs` and
    /// the sensors in `faults` reporting no reading.
    pub fn new(
        profile: DisplayProfile,
        start_epoch_secs: u64,
        faults: SensorFaults,
    ) -> Result<Self, SimulatorError> {
        let mut sensor_gen = MockSensorGenerator::new(start_epoch_secs, faults);
        let mut sensor_store = SensorDataStore::new();
        for _ in 0..WARM_UP_SAMPLE_COUNT {
            sensor_store.push(&sensor_gen.next_sample(WARM_UP_STEP_SECS));
        }

        let home_page_mode = HomePageMode::Outdoor;
        let temperature_unit = TemperatureUnit::Celsius;
        let context = PageContext {
            profile,
            home_page_mode,
            temperature_unit,
            sensor_store: &sensor_store,
        };
        let page = PageWrapper::create(PageId::Home, &context)
            .ok_or(SimulatorError::PageUnavailable(PageId::Home))?;

        let mut simulator = Self {
            profile,
            home_page_mode,
            temperature_unit,
            sensor_store,
            sensor_gen,
            battery: mock_battery(),
            page,
            framebuffer: FrameBuffer::new(&profile),
        };
        simulator.deliver_state_to_page();
        Ok(simulator)
    }

    pub fn profile(&self) -> DisplayProfile {
        self.profile
    }

    pub fn page_mut(&mut self) -> &mut PageWrapper {
        &mut self.page
    }

    pub fn set_home_page_mode(&mut self, mode: HomePageMode) {
        self.home_page_mode = mode;
    }

    /// Build `page_id` the way the firmware would, without showing it.
    pub fn build_page(&mut self, page_id: PageId) -> Option<PageWrapper> {
        let context = PageContext {
            profile: self.profile,
            home_page_mode: self.home_page_mode,
            temperature_unit: self.temperature_unit,
            sensor_store: &self.sensor_store,
        };
        let mut page = PageWrapper::create(page_id, &context)?;

        if let PageWrapper::TrendPage(trend) = &mut page
            && let Some((_, window)) = trend_page_spec(page_id)
        {
            let samples = self
                .sensor_gen
                .history(history_sample_count(window), HISTORY_SAMPLE_INTERVAL_SECS);
            trend.load_historical_raw_samples(&samples, self.sensor_gen.now_secs() as u32);
        }

        self.prepare(&mut page);
        Some(page)
    }

    /// Replace the active page.
    pub fn show(&mut self, page: PageWrapper) {
        self.page = page;
    }

    /// Navigate to `page_id`; unknown pages leave the current page in place.
    pub fn navigate(&mut self, page_id: PageId) {
        match self.build_page(page_id) {
            Some(page) => {
                info!("Navigating to {:?} (shown as {:?})", page_id, page.id());
                self.page = page;
            }
            None => warn!("Page {page_id:?} is not implemented"),
        }
    }

    /// React to an action returned by the active page.
    pub fn handle_action(&mut self, action: Action) {
        match action {
            Action::NavigateToPage(page_id) => self.navigate(page_id),
            Action::GoBack => self.navigate(back_target(self.page.id())),
            Action::UpdateHomePageMode(mode) => {
                info!("Home page mode -> {mode:?}");
                self.home_page_mode = mode;
                self.navigate(PageId::Home);
            }
            Action::UpdateTemperatureUnit(unit) => {
                info!("Temperature unit -> {unit:?}");
                self.temperature_unit = unit;
                self.deliver_state_to_page();
                self.page.mark_dirty();
            }
            other => info!("Unhandled action {other:?}"),
        }
    }

    /// Produce the next mock reading and pass it to the store and the page.
    pub fn tick_sensors(&mut self, step_secs: u64) {
        let data = self.sensor_gen.next_sample(step_secs);
        self.sensor_store.push(&data);
        self.page.on_event(&PageEvent::SensorUpdate(data));
    }

    /// Draw the active page the way the firmware does, into the framebuffer
    /// and from there to the panel, then mask the bezel.
    pub fn render(&mut self, display: &mut SimulatorDisplay<Rgb565>) {
        // Drawing into memory and into a SimulatorDisplay cannot fail.
        let _ = self.framebuffer.clear(Rgb565::BLACK);
        let _ = self.page.draw_page(&mut self.framebuffer);
        self.page.mark_clean();
        let _ = self.framebuffer.flush_all(display);
        apply_bezel_mask(display, &self.profile);
    }

    fn deliver_state_to_page(&mut self) {
        let config = self.device_config();
        deliver_state(&mut self.page, config, self.battery);
    }

    /// Give a page built outside [`Self::build_page`] the current state.
    pub fn prepare(&self, page: &mut PageWrapper) {
        deliver_state(page, self.device_config(), self.battery);
    }

    fn device_config(&self) -> DeviceConfig {
        DeviceConfig {
            home_page_mode: self.home_page_mode,
            temperature_unit: self.temperature_unit,
        }
    }
}

/// Hand a page the configuration and battery state, as the firmware does
/// after every navigation.
fn deliver_state(page: &mut PageWrapper, config: DeviceConfig, battery: Option<BatteryStatus>) {
    page.on_event(&PageEvent::ConfigChanged(config));
    page.on_event(&PageEvent::BatteryUpdate(battery));
}

/// Number of history samples that fill `window`.
fn history_sample_count(window: TimeWindow) -> u32 {
    window.duration_secs() / HISTORY_SAMPLE_INTERVAL_SECS
}

/// Where "back" leads from `current`.
fn back_target(current: PageId) -> PageId {
    match current {
        PageId::DisplaySettings | PageId::Monitor => PageId::Settings,
        _ => PageId::Home,
    }
}
