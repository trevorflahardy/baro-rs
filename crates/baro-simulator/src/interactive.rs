//! Interactive SDL2 window: keyboard navigation and mouse-as-touch.
//!
//! A mouse press is a touch press, motion with the button held is a drag,
//! and releasing the button is a touch release.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics_simulator::{
    OutputSettingsBuilder, SimulatorDisplay, SimulatorEvent, Window, sdl2::Keycode,
};
use log::info;

use baro_core::pages::Page;
use baro_core::sensors::SensorType;
use baro_core::ui::{PageId, TouchEvent, TouchPoint};

use crate::app::{Simulator, SimulatorError};
use crate::cli::NamedProfile;
use crate::mock::SensorFaults;
use crate::wifi_mock::mock_network;

/// Target frame duration (~30 FPS).
const FRAME_DURATION: Duration = Duration::from_millis(33);

/// Wall-clock interval between synthetic sensor samples.
const MOCK_SAMPLE_INTERVAL: Duration = Duration::from_secs(1);

/// The network the K key opens the password keyboard for.
const KEYBOARD_NETWORK: &str = "Greenhouse";

/// Minimum interval between successive mouse presses (touch debounce).
const TOUCH_DEBOUNCE: Duration = Duration::from_millis(250);

/// One-line key summary logged at start-up.
const KEY_HELP: &str = "Keys: 1=Home 2..6=Dial (temperature, humidity, CO2, lux, pressure) \
     T=Trend of the dial on screen 7=Settings 8=Display 9=Diagnostics P=Test pattern 0=Wi-Fi \
     K=Password keyboard Q=Quit. Mock networks take the password baro-sim-pass";

/// Map a key to the page it opens. `current` is the page on screen.
fn keycode_to_page(keycode: Keycode, current: PageId) -> Option<PageId> {
    match keycode {
        Keycode::Num1 | Keycode::Kp1 => Some(PageId::Home),
        Keycode::Num2 | Keycode::Kp2 => Some(PageId::Dial(SensorType::Temperature)),
        Keycode::Num3 | Keycode::Kp3 => Some(PageId::Dial(SensorType::Humidity)),
        Keycode::Num4 | Keycode::Kp4 => Some(PageId::Dial(SensorType::Co2)),
        Keycode::Num5 | Keycode::Kp5 => Some(PageId::Dial(SensorType::Lux)),
        Keycode::Num6 | Keycode::Kp6 => Some(PageId::Dial(SensorType::Pressure)),
        Keycode::Num7 | Keycode::Kp7 => Some(PageId::Settings),
        Keycode::Num8 | Keycode::Kp8 => Some(PageId::DisplaySettings),
        Keycode::Num9 | Keycode::Kp9 => Some(PageId::Diagnostics),
        Keycode::Num0 | Keycode::Kp0 => Some(PageId::Wifi),
        Keycode::K => Some(PageId::WifiPassword(mock_network(KEYBOARD_NETWORK))),
        Keycode::P => Some(PageId::TestPattern),
        Keycode::T => match current {
            PageId::Dial(sensor) => Some(PageId::Trend(sensor)),
            _ => None,
        },
        _ => None,
    }
}

fn is_quit_key(keycode: Keycode) -> bool {
    keycode == Keycode::Q || keycode == Keycode::Escape
}

/// Convert a window point to a touch point, or `None` if the glass there is
/// not visible (outside a round panel's circle) and so cannot be touched.
fn touch_point(simulator: &Simulator, point: Point) -> Option<TouchPoint> {
    if !simulator.profile().is_visible(point) {
        return None;
    }
    let x = u16::try_from(point.x).ok()?;
    let y = u16::try_from(point.y).ok()?;
    Some(TouchPoint::new(x, y))
}

/// Mutable loop state besides the simulator itself.
struct LoopState {
    last_sample: Instant,
    last_press: Option<Instant>,
    /// Whether a press was delivered and not yet released, so mouse motion
    /// is a drag.
    touching: bool,
}

/// Run the window until the user quits, with the sensors in `faults`
/// reporting no reading.
pub fn run(
    profile: &NamedProfile,
    scale: u32,
    faults: &SensorFaults,
) -> Result<(), SimulatorError> {
    let start_epoch_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut simulator = Simulator::new(profile.profile, start_epoch_secs, faults.clone())?;

    let size = profile.profile.size();
    info!(
        "Display {}: {}x{} (scale {}x)",
        profile.name, size.width, size.height, scale
    );
    info!("{KEY_HELP}");

    let mut display = SimulatorDisplay::<Rgb565>::new(size);
    let output_settings = OutputSettingsBuilder::new().scale(scale).build();
    let title = format!("Baro Simulator - {}", profile.name);
    let mut window = Window::new(&title, &output_settings);

    // The SDL window is created lazily by the first `update()`; `events()`
    // panics if called before it.
    simulator.render(&mut display);
    window.update(&display);

    let mut state = LoopState {
        last_sample: Instant::now(),
        last_press: None,
        touching: false,
    };

    loop {
        let frame_start = Instant::now();
        for event in window.events() {
            if !handle_event(&mut simulator, &mut state, event) {
                info!("Simulator exiting");
                return Ok(());
            }
        }

        if state.last_sample.elapsed() >= MOCK_SAMPLE_INTERVAL {
            simulator.tick_sensors(MOCK_SAMPLE_INTERVAL.as_secs());
            state.last_sample = Instant::now();
        }

        simulator.page_mut().update();
        if simulator.page_mut().is_dirty() {
            simulator.render(&mut display);
        }
        window.update(&display);

        if let Some(remaining) = FRAME_DURATION.checked_sub(frame_start.elapsed()) {
            std::thread::sleep(remaining);
        }
    }
}

/// Apply one SDL event. Returns `false` when the simulator should quit.
fn handle_event(simulator: &mut Simulator, state: &mut LoopState, event: SimulatorEvent) -> bool {
    match event {
        SimulatorEvent::Quit => return false,
        SimulatorEvent::KeyDown { keycode, .. } => {
            if is_quit_key(keycode) {
                return false;
            }
            let current = simulator.page_mut().id();
            if let Some(page_id) = keycode_to_page(keycode, current) {
                simulator.navigate(page_id);
            }
        }
        SimulatorEvent::MouseButtonDown { point, .. } => {
            let debounced = state
                .last_press
                .is_some_and(|last| last.elapsed() < TOUCH_DEBOUNCE);
            if !debounced && let Some(touch) = touch_point(simulator, point) {
                state.last_press = Some(Instant::now());
                state.touching = true;
                forward_touch(simulator, TouchEvent::Press(touch));
            }
        }
        SimulatorEvent::MouseMove { point } => {
            if state.touching
                && let Some(touch) = touch_point(simulator, point)
            {
                forward_touch(simulator, TouchEvent::Drag(touch));
            }
        }
        SimulatorEvent::MouseButtonUp { point, .. } => {
            if state.touching
                && let Some(touch) = touch_point(simulator, point)
            {
                forward_touch(simulator, TouchEvent::Release(touch));
            }
            state.touching = false;
        }
        _ => {}
    }
    true
}

fn forward_touch(simulator: &mut Simulator, touch: TouchEvent) {
    if let Some(action) = simulator.page_mut().handle_touch(touch) {
        info!("Touch -> {action:?}");
        simulator.handle_action(action);
    }
}
