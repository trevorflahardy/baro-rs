//! Display Manager for handling screen rendering and page management
//!
//! This module provides an async task-based display management system that:
//! - Manages the current active page
//! - Handles page transitions
//! - Renders updates to the display asynchronously
//! - Receives page change requests via channels

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::{Channel, Receiver, Sender};
use embassy_sync::mutex::Mutex as AsyncMutex;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use log::{debug, error, info, trace};

use crate::app_state::AppState;
use crate::config::{BrightnessLevel, DeviceConfig, TemperatureUnit};
#[cfg(feature = "render-profile")]
use crate::diagnostics::render_profile;
use crate::diagnostics::{DEVICE_STATUS, FrameReport, FrameSample, FrameSummary, FrameWindow};
#[cfg(feature = "render-bench")]
use crate::diagnostics::{MAX_BENCH_FRAMES, RENDER_BENCH_REPORT, RenderBenchReport, StageTiming};
use crate::display_profile::DisplayProfile;
use crate::framebuffer::{FrameBuffer, FrameLocation, PanelRows};
use crate::pages::factory::{PageContext, back_target};
use crate::pages::home::FacePage;
use crate::pages::page::{Page, PageWrapper};
use crate::power::BatteryStatus;
use crate::sensor_store::SensorDataStore;
use crate::storage::accumulator::RollupEvent;
use crate::storage::{RollupTier, TimeWindow};
use crate::ui::{Action, PageEvent, PageId, SensorData, TouchEvent};
use crate::wifi::{self, WIFI_STATE, WifiCommand};

extern crate alloc;
use alloc::boxed::Box;

/// Channel capacity for page change requests
const PAGE_CHANGE_CAPACITY: usize = 4;

const MICROS_PER_SEC: u64 = 1_000_000;

/// How often the timing of the frames drawn since the last line is logged.
const FRAME_LOG_INTERVAL_SECS: u64 = 30;

/// Most actions a page may ask for by itself after one request, so a page
/// that keeps asking cannot hold the display.
const PAGE_ACTIONS_PER_REQUEST: usize = 4;

/// Reads a monotonic clock in microseconds. The platform supplies it, so
/// frames can be timed without this crate knowing a timer.
pub type MicrosClock = fn() -> u64;

/// A panel whose brightness can be set. Each board's display implements it,
/// so the display manager can dim a panel without knowing its controller.
pub trait PanelBrightness: DrawTarget {
    /// Set the brightness of the whole panel, from 0 (off) to `u8::MAX`
    /// (full).
    fn set_panel_brightness(&mut self, value: u8) -> Result<(), Self::Error>;
}

/// Microseconds from `start` to `end`, saturating at what a sample holds.
/// Drops the drags and the release of a tap whose press already changed what
/// is shown, so one physical tap never acts twice.
///
/// A new press always gets through and ends the guard, so a release that
/// never arrives cannot swallow the next tap.
#[derive(Debug, Default)]
struct TapGuard {
    press_acted: bool,
}

impl TapGuard {
    /// The press of the tap in progress changed what is shown.
    fn press_acted(&mut self) {
        self.press_acted = true;
    }

    /// Whether `event` belongs to a tap that has already acted and must not
    /// reach the page.
    fn swallows(&mut self, event: &TouchEvent) -> bool {
        match event {
            TouchEvent::Press(_) => {
                self.press_acted = false;
                false
            }
            TouchEvent::Drag(_) => self.press_acted,
            TouchEvent::Release(_) => core::mem::take(&mut self.press_acted),
        }
    }
}

/// A touch as the log shows it. On the password keyboard the position is
/// left out: it tells which key was pressed.
struct LoggedTouch {
    event: TouchEvent,
    hide_position: bool,
}

impl core::fmt::Debug for LoggedTouch {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if !self.hide_position {
            return write!(f, "{:?}", self.event);
        }
        f.write_str(match self.event {
            TouchEvent::Press(_) => "Press",
            TouchEvent::Drag(_) => "Drag",
            TouchEvent::Release(_) => "Release",
        })
    }
}

fn elapsed_micros(start: u64, end: u64) -> u32 {
    u32::try_from(end.saturating_sub(start)).unwrap_or(u32::MAX)
}

/// Request to change the current page or update the display
#[derive(Debug, Clone)]
pub enum DisplayRequest {
    /// Navigate to a specific page
    NavigateToPage(PageId),
    /// Force a redraw of the current page
    Redraw,
    /// Handle a touch event on the current page
    HandleTouch(TouchEvent),
    /// Update the display with new rollup data
    UpdateData(Box<RollupEvent>),
    /// Battery state changed; `None` means no battery is connected
    UpdateBattery(Option<BatteryStatus>),
    /// The device status changed; pages that show it take a new snapshot
    RefreshStatus,
    /// The Wi-Fi state changed; pages that show it take a new snapshot
    RefreshWifi,
    /// Draw the page on screen `frames` times (at most
    /// [`MAX_BENCH_FRAMES`]), time every stage and signal
    /// [`RENDER_BENCH_REPORT`]. Nothing else runs meanwhile. Only with the
    /// `render-bench` feature.
    #[cfg(feature = "render-bench")]
    Benchmark { frames: u8 },
}

/// Global channel for display requests
pub static DISPLAY_CHANNEL: Channel<CriticalSectionRawMutex, DisplayRequest, PAGE_CHANGE_CAPACITY> =
    Channel::new();

/// Display manager that owns the display and manages page rendering
pub struct DisplayManager<D>
where
    D: DrawTarget<Color = Rgb565> + PanelBrightness + PanelRows<Error = <D as DrawTarget>::Error>,
{
    display: D,
    framebuffer: FrameBuffer,
    current_page: PageWrapper,
    /// Geometry of the panel being driven
    profile: DisplayProfile,
    needs_redraw: bool,
    /// Current temperature display unit (loaded from device config)
    temperature_unit: TemperatureUnit,
    /// Brightness level the panel was last set to
    brightness: BrightnessLevel,
    /// Centralized sensor data store — survives page navigation
    sensor_store: SensorDataStore,
    /// Last reported battery state (`None` until the board reports one,
    /// or when running without a battery)
    battery: Option<BatteryStatus>,
    /// Keeps the rest of a tap away from the page once its press has acted.
    tap_guard: TapGuard,
    clock: MicrosClock,
    /// Frames drawn since the last timing line was logged
    frame_window: FrameWindow,
    /// Clock reading when `frame_window` was started
    frame_window_started_micros: u64,
    /// The last timing summary that was logged
    logged_frames: Option<FrameSummary>,
    /// Revision of the Wi-Fi state the page was last handed
    wifi_revision: Option<u32>,
}

impl<D> DisplayManager<D>
where
    D: DrawTarget<Color = Rgb565> + PanelBrightness + PanelRows<Error = <D as DrawTarget>::Error>,
{
    /// Where the frame on the panel is stored, for a screenshot taken
    /// through a debug probe.
    pub fn frame_location(&self) -> FrameLocation {
        self.framebuffer.shown_location()
    }

    /// Create a display manager driving `display`, a panel described by
    /// `profile`, timing its frames with `clock`
    pub fn new(display: D, profile: DisplayProfile, clock: MicrosClock) -> Self {
        // Start on the face; the firmware navigates to its boot page once
        // the device is up.
        let home = FacePage::new(profile);

        Self {
            display,
            framebuffer: FrameBuffer::new(&profile),
            current_page: PageWrapper::Home(Box::new(home)),
            profile,
            needs_redraw: true,
            temperature_unit: TemperatureUnit::default(),
            brightness: BrightnessLevel::default(),
            sensor_store: SensorDataStore::new(),
            battery: None,
            tap_guard: TapGuard::default(),
            clock,
            frame_window: FrameWindow::new(),
            frame_window_started_micros: clock(),
            logged_frames: None,
            wifi_revision: None,
        }
    }

    /// Navigate to a new page
    async fn navigate_to<SD, DD, TD>(
        &mut self,
        page_id: PageId,
        app_state: &'static AsyncMutex<CriticalSectionRawMutex, AppState<'static, SD, DD, TD>>,
    ) where
        SD: embedded_hal::spi::SpiDevice<u8>,
        DD: embedded_hal::delay::DelayNs,
        TD: embedded_sdmmc::TimeSource,
    {
        debug!("Navigating to page: {:?}", page_id);
        let page = PageWrapper::create(page_id, &self.page_context());
        self.show(page, app_state).await;
    }

    fn page_context(&self) -> PageContext<'_> {
        PageContext {
            profile: self.profile,
            temperature_unit: self.temperature_unit,
            brightness: self.brightness,
            sensor_store: &self.sensor_store,
        }
    }

    /// Make `page` the current page, loading its history if it is a trend
    /// page and handing it the current configuration and battery state.
    async fn show<SD, DD, TD>(
        &mut self,
        mut page: PageWrapper,
        app_state: &'static AsyncMutex<CriticalSectionRawMutex, AppState<'static, SD, DD, TD>>,
    ) where
        SD: embedded_hal::spi::SpiDevice<u8>,
        DD: embedded_hal::delay::DelayNs,
        TD: embedded_sdmmc::TimeSource,
    {
        if let PageWrapper::TrendPage(trend) = &mut page {
            let window = trend.window();
            Self::load_trend_data(app_state, trend, window).await;
        }
        self.current_page = page;
        self.needs_redraw = true;

        self.broadcast_config();
        Page::on_event(
            &mut self.current_page,
            &PageEvent::BatteryUpdate(self.battery),
        );
        self.refresh_status();
        self.wifi_revision = None;
        self.refresh_wifi();
    }

    /// Hand the active page the Wi-Fi state, unless it already has this
    /// revision of it.
    fn refresh_wifi(&mut self) {
        let (state, revision) = WIFI_STATE.snapshot();
        if self.wifi_revision == Some(revision) {
            return;
        }
        self.wifi_revision = Some(revision);
        if Page::on_event(&mut self.current_page, &PageEvent::Wifi(Box::new(state))) {
            self.needs_redraw = true;
        }
    }

    /// Whether the password keyboard is on screen, where a touch's position
    /// must not be logged.
    fn on_password_keyboard(&self) -> bool {
        matches!(self.current_page, PageWrapper::WifiPassword(_))
    }

    fn logged(&self, event: TouchEvent) -> LoggedTouch {
        LoggedTouch {
            event,
            hide_position: self.on_password_keyboard(),
        }
    }

    /// Take the actions the active page asks for by itself, such as the
    /// Wi-Fi panel's scan when it opens.
    async fn take_page_actions<SD, DD, TD>(
        &mut self,
        app_state: &'static AsyncMutex<CriticalSectionRawMutex, AppState<'static, SD, DD, TD>>,
    ) where
        SD: embedded_hal::spi::SpiDevice<u8>,
        DD: embedded_hal::delay::DelayNs,
        TD: embedded_sdmmc::TimeSource,
    {
        for _ in 0..PAGE_ACTIONS_PER_REQUEST {
            let Some(action) = Page::take_action(&mut self.current_page) else {
                return;
            };
            debug!(" Page asked for: {:?}", action);
            self.perform(action, app_state).await;
        }
    }

    /// Hand the active page a snapshot of the device status.
    fn refresh_status(&mut self) {
        let event = PageEvent::DeviceStatus(Box::new(DEVICE_STATUS.snapshot()));
        if Page::on_event(&mut self.current_page, &event) {
            self.needs_redraw = true;
        }
    }

    /// Load historical data for a trend page from storage
    /// This gets the appropriate rollups based on the time window and loads them into the page
    async fn load_trend_data<SD, DD, TD>(
        app_state: &'static AsyncMutex<CriticalSectionRawMutex, AppState<'static, SD, DD, TD>>,
        page: &mut crate::pages::TrendPage,
        window: TimeWindow,
    ) where
        SD: embedded_hal::spi::SpiDevice<u8>,
        DD: embedded_hal::delay::DelayNs,
        TD: embedded_sdmmc::TimeSource,
    {
        // Lock app state and get storage manager
        let state = app_state.lock().await;
        if let Some(storage) = state.storage_manager() {
            let tier = window.preferred_rollup_tier();

            // Get the current time from the latest rollup/sample
            let current_time = match tier {
                RollupTier::RawSample => {
                    let samples: alloc::vec::Vec<_> =
                        storage.get_raw_samples().iter().copied().collect();
                    let time = samples.last().map(|s| s.timestamp).unwrap_or(0);
                    page.load_historical_raw_samples(&samples, time);
                    debug!(
                        "Loaded {} raw samples, latest timestamp: {}",
                        samples.len(),
                        time
                    );
                    time
                }
                RollupTier::FiveMinute => {
                    let rollups: alloc::vec::Vec<_> =
                        storage.get_5m_rollups().iter().copied().collect();
                    let time = rollups.last().map(|r| r.start_ts + 300).unwrap_or(0);
                    page.load_historical_data(&rollups, time);
                    debug!(
                        "Loaded {} 5-minute rollups, latest timestamp: {}",
                        rollups.len(),
                        time
                    );
                    time
                }
                RollupTier::Hourly => {
                    let rollups: alloc::vec::Vec<_> =
                        storage.get_1h_rollups().iter().copied().collect();
                    let time = rollups.last().map(|r| r.start_ts + 3600).unwrap_or(0);
                    page.load_historical_data(&rollups, time);
                    debug!(
                        "Loaded {} hourly rollups, latest timestamp: {}",
                        rollups.len(),
                        time
                    );
                    time
                }
                RollupTier::Daily => {
                    let rollups: alloc::vec::Vec<_> =
                        storage.get_daily_rollups().iter().copied().collect();
                    let time = rollups.last().map(|r| r.start_ts + 86400).unwrap_or(0);
                    page.load_historical_data(&rollups, time);
                    debug!(
                        "Loaded {} daily rollups, latest timestamp: {}",
                        rollups.len(),
                        time
                    );
                    time
                }
            };

            debug!(
                "TrendPage stats after load - Current time: {}",
                current_time
            );
        }
    }

    /// Handle a touch event on the current page
    async fn handle_touch<SD, DD, TD>(
        &mut self,
        event: TouchEvent,
        app_state: &'static AsyncMutex<CriticalSectionRawMutex, AppState<'static, SD, DD, TD>>,
    ) where
        SD: embedded_hal::spi::SpiDevice<u8>,
        DD: embedded_hal::delay::DelayNs,
        TD: embedded_sdmmc::TimeSource,
    {
        debug!(" Received touch event: {:?}", self.logged(event));

        if self.tap_guard.swallows(&event) {
            debug!(" Skipping the rest of a tap whose press already acted");
            return;
        }

        // Snapshot dirty state before touch so we can detect state changes
        let was_dirty = Page::is_dirty(&self.current_page);

        if let Some(action) = Page::handle_touch(&mut self.current_page, event) {
            debug!(" Touch resulted in action: {:?}", action);
            self.perform(action, app_state).await;
        } else {
            debug!(" Touch event not handled by page");
        }

        // If the touch changed visible state (e.g. a scroll/drag mutates the
        // page's offset and marks it dirty) without returning a navigation
        // Action, nothing else would request a repaint. Trigger the normal
        // render+flush path so the screen reflects the new state immediately.
        let is_dirty_now = Page::is_dirty(&self.current_page);
        if is_dirty_now {
            self.needs_redraw = true;
        }

        // A press that changed what is shown (the page became dirty, or
        // another page took its place) has done its work: the drags and the
        // release of the same tap must not act a second time, for instance on
        // the page it navigated to.
        let is_press = matches!(event, TouchEvent::Press(_));
        if is_press && !was_dirty && is_dirty_now {
            self.tap_guard.press_acted();
        }
    }

    /// Carry out an action a page returned.
    async fn perform<SD, DD, TD>(
        &mut self,
        action: Action,
        app_state: &'static AsyncMutex<CriticalSectionRawMutex, AppState<'static, SD, DD, TD>>,
    ) where
        SD: embedded_hal::spi::SpiDevice<u8>,
        DD: embedded_hal::delay::DelayNs,
        TD: embedded_sdmmc::TimeSource,
    {
        match action {
            Action::NavigateToPage(page_id) => {
                self.navigate_to(page_id, app_state).await;
            }
            Action::GoBack => {
                let target = back_target(Page::id(&self.current_page));
                self.navigate_to(target, app_state).await;
            }
            Action::SetTrendWindow(window) => {
                if let PageWrapper::TrendPage(trend) = &self.current_page {
                    let page = PageWrapper::trend(&self.page_context(), trend.sensor(), window);
                    self.show(page, app_state).await;
                }
            }
            Action::UpdateTemperatureUnit(unit) => {
                info!(" Updating temperature unit to {:?}", unit);
                self.temperature_unit = unit;
                {
                    let mut state = app_state.lock().await;
                    let config = DeviceConfig::new(unit, state.device_config.brightness);
                    state.set_device_config(config);
                }
                // Notify the active page so it redraws with the new unit
                self.broadcast_config();
                self.needs_redraw = true;
            }
            Action::UpdateBrightness(level) => {
                info!(" Setting brightness to {:?}", level);
                self.apply_brightness(level);
                {
                    let mut state = app_state.lock().await;
                    let config = DeviceConfig::new(state.device_config.temperature_unit, level);
                    state.set_device_config(config);
                }
                self.broadcast_config();
                self.needs_redraw = true;
            }
            Action::ScanNetworks => {
                wifi::request(WifiCommand::Scan);
            }
            Action::JoinNetwork(credentials) => {
                info!(" Joining Wi-Fi network {}", credentials.name.as_str());
                if !wifi::request_join(credentials) {
                    self.refresh_wifi();
                }
            }
            Action::ForgetNetwork => {
                wifi::request(WifiCommand::Forget);
            }
            Action::ToggleSetting(_) | Action::RefreshData | Action::Custom(_) => {
                debug!(" Unhandled action: {:?}", action);
            }
        }
    }

    /// Build a `ConfigChanged` event from the current display manager state
    /// and deliver it to the active page so it can adapt (e.g. temperature unit).
    fn broadcast_config(&mut self) {
        let config = DeviceConfig::new(self.temperature_unit, self.brightness);
        Page::on_event(&mut self.current_page, &PageEvent::ConfigChanged(config));
    }

    /// Take the device configuration at boot: the temperature unit pages
    /// show, and the brightness, which is sent to the panel.
    pub fn apply_config(&mut self, config: DeviceConfig) {
        self.temperature_unit = config.temperature_unit;
        self.apply_brightness(config.brightness);
    }

    /// Set the panel to `level`. A panel that refuses keeps its brightness;
    /// the level is kept either way, as it is what the user chose.
    fn apply_brightness(&mut self, level: BrightnessLevel) {
        self.brightness = level;
        if self
            .display
            .set_panel_brightness(level.panel_value())
            .is_err()
        {
            error!("Could not set the panel brightness to {:?}", level);
        }
    }

    /// Geometry of the panel this manager drives
    pub fn profile(&self) -> DisplayProfile {
        self.profile
    }

    /// Record a new battery state and let the active page react to it
    fn update_battery(&mut self, status: Option<BatteryStatus>) {
        self.battery = status;
        if Page::on_event(&mut self.current_page, &PageEvent::BatteryUpdate(status)) {
            self.needs_redraw = true;
        }
    }

    /// Update the current page with new data
    fn update_data(&mut self, event: Box<RollupEvent>) {
        debug!(" Received data update: {:?}", event);

        // Dispatch raw RollupEvent to pages that need it (like TrendPage)
        let rollup_page_event = PageEvent::RollupEvent(event.clone());
        let needs_redraw_rollup = Page::on_event(&mut self.current_page, &rollup_page_event);

        // Convert RollupEvent to PageEvent and dispatch to current page
        match *event {
            RollupEvent::RawSample(sample) => {
                debug!("{}", sample);

                // Readings in display units; a missing sensor stays `None`.
                let sensor_data = SensorData::from_raw_sample(&sample);

                // Persist into the centralized store so future page
                // navigations start with current data.
                self.sensor_store.push(&sensor_data);

                let page_event = PageEvent::SensorUpdate(sensor_data);
                let needs_redraw = Page::on_event(&mut self.current_page, &page_event);

                if needs_redraw || needs_redraw_rollup {
                    debug!(" Page marked for redraw after sensor update");
                    self.needs_redraw = true;
                }
            }
            RollupEvent::Rollup5m(rollup)
            | RollupEvent::Rollup1h(rollup)
            | RollupEvent::RollupDaily(rollup) => {
                debug!("{}", rollup);

                // Rollups reach pages only as the `RollupEvent` above (trend
                // graphs). Live readings come from raw samples alone, so a
                // window average never stands in for a sensor that has just
                // gone missing.
                if needs_redraw_rollup {
                    debug!(" Page marked for redraw after rollup update");
                    self.needs_redraw = true;
                }
            }
        }
    }

    /// Render the current page if needed.
    ///
    /// Drawing targets the PSRAM framebuffer first. After the page finishes,
    /// only the bounding rectangle of pixels that actually changed is flushed
    /// to the hardware display over SPI — eliminating the black-flash flicker
    /// that previously occurred when the full screen was cleared each frame.
    fn render(&mut self) -> Result<(), <D as DrawTarget>::Error> {
        if self.needs_redraw {
            debug!(" Rendering page to framebuffer");
            let draw_started = (self.clock)();

            // Clear the framebuffer (only pixels that differ will be marked dirty)
            let _ = self.framebuffer.clear(Rgb565::BLACK);

            // Draw the current page into the RAM framebuffer (infallible)
            let _ = self.current_page.draw_page(&mut self.framebuffer);
            Page::mark_clean(&mut self.current_page);

            // Flush only the changed region to the hardware display
            let flush_started = (self.clock)();
            let flushed = self.framebuffer.flush(&mut self.display)?;
            let finished = (self.clock)();

            self.needs_redraw = false;
            self.record_frame(FrameSample {
                draw_micros: elapsed_micros(draw_started, flush_started),
                flush_micros: elapsed_micros(flush_started, finished),
                flushed,
            });
        }
        self.log_frame_timing_when_due();
        Ok(())
    }

    /// Draw the page on screen `frames` times, sending the whole frame each
    /// time, and report how long each stage took (and, with the
    /// `render-profile` feature, where the cycles went).
    #[cfg(feature = "render-bench")]
    fn benchmark(&mut self, frames: usize) -> Result<(), <D as DrawTarget>::Error> {
        let frames = frames.min(MAX_BENCH_FRAMES);
        let mut clear = [0; MAX_BENCH_FRAMES];
        let mut page_draw = [0; MAX_BENCH_FRAMES];
        let mut compare = [0; MAX_BENCH_FRAMES];
        let mut send_whole = [0; MAX_BENCH_FRAMES];

        // Start from a panel that shows this page, so every comparison is
        // the one a redraw that changes nothing makes.
        let _ = self.framebuffer.clear(Rgb565::BLACK);
        let _ = self.current_page.draw_page(&mut self.framebuffer);
        self.framebuffer.flush_all(&mut self.display)?;

        #[cfg(feature = "render-profile")]
        render_profile::reset();
        for frame in 0..frames {
            let started = (self.clock)();
            let _ = self.framebuffer.clear(Rgb565::BLACK);
            let cleared = (self.clock)();
            let _ = self.current_page.draw_page(&mut self.framebuffer);
            let drawn = (self.clock)();
            let _ = core::hint::black_box(self.framebuffer.differs_from_panel());
            let compared = (self.clock)();
            self.framebuffer.flush_all(&mut self.display)?;
            let sent = (self.clock)();

            clear[frame] = elapsed_micros(started, cleared);
            page_draw[frame] = elapsed_micros(cleared, drawn);
            compare[frame] = elapsed_micros(drawn, compared);
            send_whole[frame] = elapsed_micros(compared, sent);
        }
        Page::mark_clean(&mut self.current_page);
        self.needs_redraw = false;

        let frames_drawn = u32::try_from(frames).unwrap_or(u32::MAX);
        #[cfg(feature = "render-profile")]
        let profile = Some(
            render_profile::snapshot()
                .per_frame(frames_drawn, render_profile::cpu_mhz().unwrap_or_default()),
        );
        #[cfg(not(feature = "render-profile"))]
        let profile = None;
        let report = RenderBenchReport {
            frames: frames_drawn,
            clear: StageTiming::of(&mut clear[..frames]),
            page_draw: StageTiming::of(&mut page_draw[..frames]),
            compare: StageTiming::of(&mut compare[..frames]),
            send_whole: StageTiming::of(&mut send_whole[..frames]),
            profile,
        };
        info!("Render benchmark:\n{}", report);
        RENDER_BENCH_REPORT.signal(report);
        Ok(())
    }

    /// Count a frame towards the next timing line and publish it for the
    /// diagnostics page.
    fn record_frame(&mut self, sample: FrameSample) {
        self.frame_window.record(sample);
        let report = FrameReport {
            last: sample,
            interval: self.logged_frames.or(self.frame_window.summary()),
        };
        DEVICE_STATUS.update(|status| status.frames = Some(report));
    }

    /// Log one line for the frames of the interval that just ended. An
    /// interval without a frame logs nothing.
    fn log_frame_timing_when_due(&mut self) {
        let now = (self.clock)();
        let elapsed = now.saturating_sub(self.frame_window_started_micros);
        if elapsed < FRAME_LOG_INTERVAL_SECS * MICROS_PER_SEC {
            return;
        }
        self.frame_window_started_micros = now;
        if let Some(summary) = self.frame_window.take_summary() {
            info!("Frame timing: {}", summary);
            self.logged_frames = Some(summary);
        }
    }

    /// Process a display request
    async fn process_request<SD, DD, TD>(
        &mut self,
        request: DisplayRequest,
        app_state: &'static AsyncMutex<CriticalSectionRawMutex, AppState<'static, SD, DD, TD>>,
    ) -> Result<(), <D as DrawTarget>::Error>
    where
        SD: embedded_hal::spi::SpiDevice<u8>,
        DD: embedded_hal::delay::DelayNs,
        TD: embedded_sdmmc::TimeSource,
    {
        // A Wi-Fi notification may have been dropped from a full channel;
        // every request catches the page up.
        self.refresh_wifi();
        match request {
            DisplayRequest::NavigateToPage(page_id) => {
                debug!(" -> NavigateToPage: {:?}", page_id);
                self.navigate_to(page_id, app_state).await;
            }
            DisplayRequest::Redraw => {
                debug!(" -> Redraw");
                self.needs_redraw = true;
            }
            DisplayRequest::HandleTouch(event) => {
                debug!(" -> HandleTouch: {:?}", self.logged(event));
                self.handle_touch(event, app_state).await;
            }
            DisplayRequest::UpdateData(event) => {
                debug!(" -> UpdateData: {:?}", event);
                self.update_data(event);
            }
            DisplayRequest::UpdateBattery(status) => {
                debug!(" -> UpdateBattery: {:?}", status);
                self.update_battery(status);
            }
            DisplayRequest::RefreshStatus => self.refresh_status(),
            DisplayRequest::RefreshWifi => self.refresh_wifi(),
            #[cfg(feature = "render-bench")]
            DisplayRequest::Benchmark { frames } => self.benchmark(usize::from(frames))?,
        }
        self.take_page_actions(app_state).await;

        // Render if needed
        if self.needs_redraw {
            debug!(" Rendering page");
        }
        self.render()
    }

    /// Run the display manager task
    ///
    /// This async function processes display requests from the channel
    /// and updates the display accordingly.
    pub async fn run<SD, DD, TD>(
        &mut self,
        receiver: Receiver<'_, CriticalSectionRawMutex, DisplayRequest, PAGE_CHANGE_CAPACITY>,
        app_state: &'static AsyncMutex<CriticalSectionRawMutex, AppState<'static, SD, DD, TD>>,
    ) where
        SD: embedded_hal::spi::SpiDevice<u8>,
        DD: embedded_hal::delay::DelayNs,
        TD: embedded_sdmmc::TimeSource,
        <D as DrawTarget>::Error: core::fmt::Debug,
    {
        info!(" Display manager task started");

        // Initial render
        if let Err(e) = self.render() {
            error!(" Display render error: {:?}", e);
        }

        loop {
            // Wait for a display request
            trace!(" Display manager: Waiting for request...");
            let request = receiver.receive().await;

            // Process the request
            if let Err(e) = self.process_request(request, app_state).await {
                error!(" Error processing request: {:?}", e);
            }
        }
    }
}

/// Helper to get a display request sender
pub fn get_display_sender()
-> Sender<'static, CriticalSectionRawMutex, DisplayRequest, PAGE_CHANGE_CAPACITY> {
    DISPLAY_CHANNEL.sender()
}

/// Helper to get a display request receiver
pub fn get_display_receiver()
-> Receiver<'static, CriticalSectionRawMutex, DisplayRequest, PAGE_CHANGE_CAPACITY> {
    DISPLAY_CHANNEL.receiver()
}

#[cfg(test)]
mod tests {
    use core::convert::Infallible;
    use core::sync::atomic::{AtomicU64, Ordering};

    use embedded_graphics::Pixel;
    use embedded_graphics::primitives::Rectangle;

    use super::*;
    use crate::ui::core::TouchPoint;

    const PANEL: DisplayProfile = DisplayProfile::round(240);

    /// Microseconds the test clock advances every time it is read.
    const TICK_MICROS: u64 = 2_000;

    /// A panel that accepts everything, shows nothing and remembers the
    /// brightness it was set to.
    #[derive(Default)]
    struct Panel {
        brightness: Option<u8>,
    }

    impl PanelBrightness for Panel {
        fn set_panel_brightness(&mut self, value: u8) -> Result<(), Self::Error> {
            self.brightness = Some(value);
            Ok(())
        }
    }

    impl OriginDimensions for Panel {
        fn size(&self) -> Size {
            PANEL.size()
        }
    }

    impl PanelRows for Panel {
        type Error = Infallible;

        fn write_rows<'a, I>(&mut self, _area: &Rectangle, _rows: I) -> Result<(), Self::Error>
        where
            I: Iterator<Item = &'a [u16]>,
        {
            Ok(())
        }
    }

    impl DrawTarget for Panel {
        type Color = Rgb565;
        type Error = Infallible;

        fn draw_iter<I>(&mut self, _pixels: I) -> Result<(), Self::Error>
        where
            I: IntoIterator<Item = Pixel<Self::Color>>,
        {
            Ok(())
        }

        fn fill_contiguous<I>(&mut self, _area: &Rectangle, _colors: I) -> Result<(), Self::Error>
        where
            I: IntoIterator<Item = Self::Color>,
        {
            Ok(())
        }
    }

    fn ticking_clock() -> u64 {
        static NOW_MICROS: AtomicU64 = AtomicU64::new(0);
        NOW_MICROS.fetch_add(TICK_MICROS, Ordering::Relaxed)
    }

    /// A clock that never advances.
    fn stopped_clock() -> u64 {
        0
    }

    fn slow_clock() -> u64 {
        static NOW_MICROS: AtomicU64 = AtomicU64::new(0);
        NOW_MICROS.fetch_add(FRAME_LOG_INTERVAL_SECS * MICROS_PER_SEC, Ordering::Relaxed)
    }

    #[test]
    fn a_new_manager_leaves_the_panel_brightness_alone() {
        let manager = DisplayManager::new(Panel::default(), PANEL, stopped_clock);
        assert_eq!(manager.display.brightness, None);
        assert_eq!(manager.brightness, BrightnessLevel::Full);
    }

    #[test]
    fn the_configured_brightness_is_sent_to_the_panel() {
        let mut manager = DisplayManager::new(Panel::default(), PANEL, stopped_clock);
        let config = DeviceConfig::new(TemperatureUnit::Fahrenheit, BrightnessLevel::Low);
        manager.apply_config(config);

        assert_eq!(
            manager.display.brightness,
            Some(BrightnessLevel::Low.panel_value())
        );
        assert_eq!(manager.page_context().brightness, BrightnessLevel::Low);
        assert_eq!(manager.temperature_unit, TemperatureUnit::Fahrenheit);
    }

    #[test]
    fn every_level_reaches_the_panel_as_its_panel_value() {
        let mut manager = DisplayManager::new(Panel::default(), PANEL, stopped_clock);
        for level in BrightnessLevel::ALL {
            manager.apply_brightness(level);
            assert_eq!(manager.display.brightness, Some(level.panel_value()));
        }
    }

    #[test]
    fn a_rendered_frame_is_timed() {
        let mut manager = DisplayManager::new(Panel::default(), PANEL, ticking_clock);
        assert_eq!(manager.render(), Ok(()));

        let summary = manager.frame_window.summary();
        assert_eq!(summary.map(|summary| summary.frames), Some(1));
        assert_eq!(summary.map(|summary| summary.draw_max_millis), Some(2));
        assert_eq!(summary.map(|summary| summary.flush_max_millis), Some(2));
        assert!(summary.and_then(|summary| summary.largest_box).is_some());
    }

    #[test]
    fn nothing_is_timed_without_a_redraw() {
        let mut manager = DisplayManager::new(Panel::default(), PANEL, stopped_clock);
        assert_eq!(manager.render(), Ok(()));
        assert_eq!(manager.render(), Ok(()));
        assert_eq!(
            manager.frame_window.summary().map(|summary| summary.frames),
            Some(1)
        );
    }

    #[test]
    fn a_drawn_page_is_clean_so_an_idle_touch_draws_nothing() {
        let mut manager = DisplayManager::new(Panel::default(), PANEL, stopped_clock);
        assert!(Page::is_dirty(&manager.current_page));
        assert_eq!(manager.render(), Ok(()));
        assert!(!Page::is_dirty(&manager.current_page));
    }

    const SOMEWHERE: TouchPoint = TouchPoint { x: 10, y: 10 };

    #[test]
    fn a_tap_whose_press_did_nothing_reaches_the_page_whole() {
        let mut guard = TapGuard::default();
        assert!(!guard.swallows(&TouchEvent::Press(SOMEWHERE)));
        assert!(!guard.swallows(&TouchEvent::Drag(SOMEWHERE)));
        assert!(!guard.swallows(&TouchEvent::Release(SOMEWHERE)));
    }

    #[test]
    fn the_rest_of_a_tap_is_dropped_once_its_press_acted() {
        let mut guard = TapGuard::default();
        assert!(!guard.swallows(&TouchEvent::Press(SOMEWHERE)));
        guard.press_acted();
        assert!(guard.swallows(&TouchEvent::Drag(SOMEWHERE)));
        assert!(guard.swallows(&TouchEvent::Release(SOMEWHERE)));
        assert!(!guard.swallows(&TouchEvent::Release(SOMEWHERE)));
    }

    #[test]
    fn a_new_press_gets_through_when_the_release_never_came() {
        let mut guard = TapGuard::default();
        guard.press_acted();
        assert!(!guard.swallows(&TouchEvent::Press(SOMEWHERE)));
        assert!(!guard.swallows(&TouchEvent::Release(SOMEWHERE)));
    }

    #[test]
    fn the_window_starts_over_once_its_interval_has_passed() {
        let mut manager = DisplayManager::new(Panel::default(), PANEL, slow_clock);
        assert_eq!(manager.render(), Ok(()));
        assert_eq!(manager.frame_window.summary(), None);
        assert_eq!(manager.logged_frames.map(|summary| summary.frames), Some(1));
    }
}
