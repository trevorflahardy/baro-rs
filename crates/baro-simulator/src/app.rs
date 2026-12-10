//! Simulator state shared by the interactive window and headless screenshots.
//!
//! Mirrors what the firmware's `DisplayManager` does around a page: build it
//! through [`PageWrapper::create`], load trend history, hand it the current
//! configuration, battery state, device status and Wi-Fi state, and react to
//! the actions it returns, including the ones a page asks for by itself.

use std::fmt;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics_simulator::SimulatorDisplay;
use log::info;

use baro_core::config::{BrightnessLevel, DeviceConfig, TemperatureUnit};
use baro_core::diagnostics::DeviceStatus;
use baro_core::display_profile::DisplayProfile;
use baro_core::framebuffer::{ByPixel, FrameBuffer};
use baro_core::pages::{Page, PageContext, PageWrapper, back_target};
use baro_core::power::BatteryStatus;
use baro_core::sensor_store::SensorDataStore;
use baro_core::sensors::SensorType;
use baro_core::storage::TimeWindow;
use baro_core::ui::{Action, PageEvent, PageId};
use baro_core::wifi::{WifiCommand, WifiState};

use crate::bezel::apply_bezel_mask;
use crate::mock::{MockSensorGenerator, SensorFaults, mock_battery, mock_device_status};
use crate::wifi_mock::MockWifi;

/// Readings pushed into the sensor store at start-up, so pages open on
/// settled values.
const WARM_UP_SAMPLE_COUNT: u32 = 60;

/// Simulated seconds between warm-up readings.
const WARM_UP_STEP_SECS: u64 = 10;

/// Most actions a page may ask for by itself in a row, as on the device.
const PAGE_ACTIONS_PER_STEP: usize = 4;

/// Errors that stop the simulator.
#[derive(Debug)]
pub enum SimulatorError {
    /// A screenshot could not be written.
    Screenshot(String),
}

impl fmt::Display for SimulatorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Screenshot(message) => write!(f, "screenshot failed: {message}"),
        }
    }
}

/// Everything the simulator keeps between frames.
pub struct Simulator {
    profile: DisplayProfile,
    temperature_unit: TemperatureUnit,
    /// Level the brightness setting shows. The window is not dimmed.
    brightness: BrightnessLevel,
    sensor_store: SensorDataStore,
    sensor_gen: MockSensorGenerator,
    faults: SensorFaults,
    /// Mock clock when the simulated device booted.
    boot_epoch_secs: u64,
    /// Panic message the mock device reports from its last boot.
    last_panic: Option<&'static str>,
    battery: Option<BatteryStatus>,
    wifi: MockWifi,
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
        let mut sensor_gen = MockSensorGenerator::new(start_epoch_secs, faults.clone());
        let mut sensor_store = SensorDataStore::new();
        for _ in 0..WARM_UP_SAMPLE_COUNT {
            sensor_store.push(&sensor_gen.next_sample(WARM_UP_STEP_SECS));
        }

        let temperature_unit = TemperatureUnit::Celsius;
        let brightness = BrightnessLevel::default();
        let context = PageContext {
            profile,
            temperature_unit,
            brightness,
            sensor_store: &sensor_store,
        };
        let page = PageWrapper::create(PageId::Home, &context);

        let mut simulator = Self {
            profile,
            temperature_unit,
            brightness,
            sensor_store,
            sensor_gen,
            faults,
            boot_epoch_secs: start_epoch_secs,
            last_panic: None,
            battery: mock_battery(),
            wifi: MockWifi::new(),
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

    fn context(&self) -> PageContext<'_> {
        PageContext {
            profile: self.profile,
            temperature_unit: self.temperature_unit,
            brightness: self.brightness,
            sensor_store: &self.sensor_store,
        }
    }

    /// Build `page_id` the way the firmware would, without showing it.
    pub fn build_page(&mut self, page_id: PageId) -> PageWrapper {
        let page = PageWrapper::create(page_id, &self.context());
        self.finish(page)
    }

    /// Build the trend page for `sensor` over `window`.
    pub fn build_trend(&mut self, sensor: SensorType, window: TimeWindow) -> PageWrapper {
        let page = PageWrapper::trend(&self.context(), sensor, window);
        self.finish(page)
    }

    /// Load a trend page's history and hand any page the current state.
    fn finish(&self, mut page: PageWrapper) -> PageWrapper {
        if let PageWrapper::TrendPage(trend) = &mut page {
            let window = trend.window();
            let count = window.max_points() as u32;
            let samples = self
                .sensor_gen
                .history(count, window.duration_secs() / count.max(1));
            trend.load_historical_raw_samples(&samples, self.sensor_gen.now_secs() as u32);
        }
        self.prepare(&mut page);
        page
    }

    /// Replace the active page.
    pub fn show(&mut self, page: PageWrapper) {
        self.page = page;
    }

    /// Navigate to `page_id`.
    pub fn navigate(&mut self, page_id: PageId) {
        info!("Navigating to {page_id:?}");
        self.page = self.build_page(page_id);
        self.take_page_actions();
    }

    /// Put the mock radio in `state`, for a screenshot.
    pub fn set_wifi_state(&mut self, state: WifiState) {
        self.wifi.set_state(state);
    }

    /// Take the actions the page on screen asks for by itself.
    pub fn take_page_actions(&mut self) {
        for _ in 0..PAGE_ACTIONS_PER_STEP {
            let Some(action) = self.page.take_action() else {
                return;
            };
            self.handle_action(action);
        }
    }

    /// Hand the mock radio `command` and the page the state it leaves.
    fn command_wifi(&mut self, command: WifiCommand) {
        self.wifi.handle(command);
        let state = Box::new(self.wifi.state().clone());
        self.page.on_event(&PageEvent::Wifi(state));
        self.take_page_actions();
    }

    /// React to an action returned by the active page.
    pub fn handle_action(&mut self, action: Action) {
        match action {
            Action::NavigateToPage(page_id) => self.navigate(page_id),
            Action::GoBack => self.navigate(back_target(self.page.id())),
            Action::SetTrendWindow(window) => {
                if let PageWrapper::TrendPage(trend) = &self.page {
                    info!("Trend window -> {}", window.label());
                    let sensor = trend.sensor();
                    self.page = self.build_trend(sensor, window);
                }
            }
            Action::UpdateTemperatureUnit(unit) => {
                info!("Temperature unit -> {unit:?}");
                self.temperature_unit = unit;
                self.deliver_state_to_page();
                self.page.mark_dirty();
            }
            Action::UpdateBrightness(level) => {
                info!("Brightness -> {level:?}");
                self.brightness = level;
                self.deliver_state_to_page();
                self.page.mark_dirty();
            }
            Action::ScanNetworks => self.command_wifi(WifiCommand::Scan),
            Action::JoinNetwork(credentials) => {
                info!("Joining {}", credentials.name.as_str());
                self.command_wifi(WifiCommand::Join(credentials));
            }
            Action::ForgetNetwork => self.command_wifi(WifiCommand::Forget),
            other => info!("Unhandled action {other:?}"),
        }
    }

    /// Produce the next mock reading and pass it to the store and the page.
    pub fn tick_sensors(&mut self, step_secs: u64) {
        let data = self.sensor_gen.next_sample(step_secs);
        self.sensor_store.push(&data);
        self.page.on_event(&PageEvent::SensorUpdate(data));
        let status = self.device_status();
        self.page.on_event(&PageEvent::DeviceStatus(status));
    }

    /// Set the level the brightness setting shows on pages built from now on.
    pub fn set_brightness(&mut self, level: BrightnessLevel) {
        self.brightness = level;
    }

    /// Make the mock device report `message` as the panic behind its last
    /// reboot, or none.
    pub fn set_last_panic(&mut self, message: Option<&'static str>) {
        self.last_panic = message;
    }

    /// What the mock device knows about itself right now.
    fn device_status(&self) -> Box<DeviceStatus> {
        let now_secs = self.sensor_gen.now_secs();
        Box::new(mock_device_status(
            &self.profile,
            &self.faults,
            now_secs,
            now_secs.saturating_sub(self.boot_epoch_secs),
            self.last_panic,
        ))
    }

    /// Draw the active page the way the firmware does, into the framebuffer
    /// and from there to the panel, then mask the bezel.
    pub fn render(&mut self, display: &mut SimulatorDisplay<Rgb565>) {
        // Drawing into memory and into a SimulatorDisplay cannot fail.
        let _ = self.framebuffer.clear(Rgb565::BLACK);
        let _ = self.page.draw_page(&mut self.framebuffer);
        self.page.mark_clean();
        let _ = self.framebuffer.flush_all(&mut ByPixel(display));
        apply_bezel_mask(display, &self.profile);
    }

    fn deliver_state_to_page(&mut self) {
        let config = self.device_config();
        let status = self.device_status();
        deliver_state(&mut self.page, config, self.battery, status);
        let wifi = Box::new(self.wifi.state().clone());
        self.page.on_event(&PageEvent::Wifi(wifi));
    }

    /// Give a page built outside [`Self::build_page`] the current state.
    pub fn prepare(&self, page: &mut PageWrapper) {
        deliver_state(
            page,
            self.device_config(),
            self.battery,
            self.device_status(),
        );
        page.on_event(&PageEvent::Wifi(Box::new(self.wifi.state().clone())));
    }

    fn device_config(&self) -> DeviceConfig {
        DeviceConfig::new(self.temperature_unit, self.brightness)
    }
}

/// Hand a page the configuration, battery state and device status, as the
/// firmware does after every navigation.
fn deliver_state(
    page: &mut PageWrapper,
    config: DeviceConfig,
    battery: Option<BatteryStatus>,
    status: Box<DeviceStatus>,
) {
    page.on_event(&PageEvent::ConfigChanged(config));
    page.on_event(&PageEvent::BatteryUpdate(battery));
    page.on_event(&PageEvent::DeviceStatus(status));
}
