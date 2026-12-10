//! Headless mode: render every page to a PNG and exit.
//!
//! Used to review layouts across display profiles without flashing a board or
//! clicking through the window. The mock clock starts at a fixed epoch so two
//! runs of the same build produce identical files.

use std::fs;
use std::path::Path;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics_simulator::{OutputSettingsBuilder, SimulatorDisplay};
use log::info;

use baro_core::config::BrightnessLevel;
use embedded_graphics::prelude::*;

use baro_core::pages::{DiagnosticsPage, Page, PageWrapper};
use baro_core::sensors::SensorType;
use baro_core::storage::TimeWindow;
use baro_core::ui::keyboard::{Key, KeyLayer};
use baro_core::ui::list::ScrollList;
use baro_core::ui::{PageEvent, PageId, TouchEvent, TouchPoint};
use baro_core::wifi::{JoinFailure, LinkState, ScanState, WifiState};

use crate::app::{Simulator, SimulatorError};
use crate::cli::{NamedProfile, sensor_slug};
use crate::mock::{MOCK_PANIC_MESSAGE, SensorFaults};
use crate::wifi_mock::{mock_network, mock_scan};

/// Mock clock start for screenshots: 2025-12-04 00:00:00 UTC.
const SCREENSHOT_EPOCH_SECS: u64 = 1_764_806_400;

/// Live readings delivered to each page after it is built.
const LIVE_SAMPLES_PER_SHOT: u32 = 3;

/// Simulated seconds between those readings (the firmware's sensor period).
const LIVE_SAMPLE_STEP_SECS: u64 = 10;

/// The network the keyboard shots type a password for.
const KEYBOARD_NETWORK: &str = "Greenhouse";
/// What the keyboard shots have typed: masked, then shown.
const TYPED_MASKED: &str = "hunter";
const TYPED_SHOWN: &str = "Garden-Gate#42";
/// Drag steps for a scrolled list: the finger moves this share of the list
/// each step, as far as the list goes.
const SCROLL_STEPS: u32 = 8;

/// One page state to capture.
enum Shot {
    Page(PageId),
    /// The settings list scrolled to its end.
    SettingsScrolled,
    /// The Wi-Fi panel with the radio in this state, scrolled to its end
    /// when `scrolled`.
    Wifi {
        state: WifiState,
        scrolled: bool,
    },
    /// The password keyboard on `layer`, with `typed` entered and shown
    /// when `reveal`; `failed` after a join turned it down.
    Keyboard {
        layer: KeyLayer,
        typed: &'static str,
        reveal: bool,
        failed: bool,
    },
    /// A trend page on a window other than its sensor's default.
    Trend(SensorType, TimeWindow),
    /// The diagnostics page after this many presses, each of which steps to
    /// the next section.
    Diagnostics {
        presses: usize,
    },
    /// The last section of the diagnostics page after a panic.
    DiagnosticsAfterPanic,
    /// The display settings with the panel at this brightness.
    DisplaySettings(BrightnessLevel),
}

/// File-name suffix of each section of the diagnostics page, in the order
/// the page steps through them.
const DIAGNOSTICS_SECTIONS: [&str; DiagnosticsPage::SECTION_COUNT] = [
    "sensors",
    "motion",
    "device",
    "bus",
    "links",
    "performance",
    "no-panic",
];

/// Every page state worth reviewing, with its file-name suffix.
fn shot_list() -> Vec<(String, Shot)> {
    let mut shots = vec![
        ("home".into(), Shot::Page(PageId::Home)),
        ("settings".into(), Shot::Page(PageId::Settings)),
        ("settings-scrolled".into(), Shot::SettingsScrolled),
        (
            "display-settings".into(),
            Shot::Page(PageId::DisplaySettings),
        ),
        (
            "display-settings-dim".into(),
            Shot::DisplaySettings(BrightnessLevel::Low),
        ),
        ("test-pattern".into(), Shot::Page(PageId::TestPattern)),
    ];
    for (presses, section) in DIAGNOSTICS_SECTIONS.iter().enumerate() {
        shots.push((
            format!("diagnostics-{section}"),
            Shot::Diagnostics { presses },
        ));
    }
    shots.push(("diagnostics-panic".into(), Shot::DiagnosticsAfterPanic));
    shots.extend(wifi_shots());
    shots.extend(keyboard_shots());
    for sensor in SensorType::ALL {
        let slug = sensor_slug(*sensor);
        shots.push((format!("dial-{slug}"), Shot::Page(PageId::Dial(*sensor))));
        shots.push((format!("trend-{slug}"), Shot::Page(PageId::Trend(*sensor))));
    }
    for window in [
        TimeWindow::OneMinute,
        TimeWindow::OneDay,
        TimeWindow::OneWeek,
    ] {
        shots.push((
            format!("trend-co2-{}", window.label()),
            Shot::Trend(SensorType::Co2, window),
        ));
    }
    shots
}

/// Render every page for `profile` into `dir`, with the sensors in `faults`
/// reporting no reading.
pub fn run(
    profile: &NamedProfile,
    scale: u32,
    dir: &Path,
    faults: &SensorFaults,
) -> Result<(), SimulatorError> {
    fs::create_dir_all(dir).map_err(|e| SimulatorError::Screenshot(e.to_string()))?;
    let mut simulator = Simulator::new(profile.profile, SCREENSHOT_EPOCH_SECS, faults.clone())?;
    let mut display = SimulatorDisplay::<Rgb565>::new(profile.profile.size());
    let output_settings = OutputSettingsBuilder::new().scale(scale).build();

    for (name, shot) in shot_list() {
        simulator.set_last_panic(match shot {
            Shot::DiagnosticsAfterPanic => Some(MOCK_PANIC_MESSAGE),
            _ => None,
        });
        simulator.set_brightness(match shot {
            Shot::DisplaySettings(level) => level,
            _ => BrightnessLevel::default(),
        });
        let page = build_shot(&mut simulator, &shot);
        simulator.show(page);
        // A few live readings, so log-style pages have entries to show.
        for _ in 0..LIVE_SAMPLES_PER_SHOT {
            simulator.tick_sensors(LIVE_SAMPLE_STEP_SECS);
        }
        simulator.page_mut().update();
        simulator.render(&mut display);

        let path = dir.join(format!("{}-{}.png", profile.name, name));
        display
            .to_rgb_output_image(&output_settings)
            .save_png(&path)
            .map_err(|e| SimulatorError::Screenshot(format!("{}: {e}", path.display())))?;
        info!("Wrote {}", path.display());
    }
    Ok(())
}

/// The Wi-Fi panel: found networks, scrolled, joining, failed, connected.
fn wifi_shots() -> Vec<(String, Shot)> {
    let scanned = WifiState {
        scan: ScanState::Done,
        networks: mock_scan(),
        ..WifiState::new()
    };
    let network = mock_network("Attic");
    let with_link = |link| WifiState {
        link,
        ..scanned.clone()
    };
    let connected = WifiState {
        saved: Some(mock_network(KEYBOARD_NETWORK)),
        ..with_link(LinkState::Connected {
            name: mock_network(KEYBOARD_NETWORK),
            ipv4: Some([192, 168, 4, 27]),
        })
    };
    let wifi = |state, scrolled| Shot::Wifi { state, scrolled };
    vec![
        ("wifi".into(), wifi(scanned.clone(), false)),
        ("wifi-scrolled".into(), wifi(connected.clone(), true)),
        (
            "wifi-scanning".into(),
            wifi(
                WifiState {
                    scan: ScanState::Scanning,
                    ..WifiState::new()
                },
                false,
            ),
        ),
        (
            "wifi-joining".into(),
            wifi(with_link(LinkState::Joining(network)), false),
        ),
        (
            "wifi-failed".into(),
            wifi(
                with_link(LinkState::Failed {
                    name: network,
                    reason: JoinFailure::WrongPassword,
                }),
                false,
            ),
        ),
        ("wifi-connected".into(), wifi(connected, false)),
    ]
}

/// The password keyboard on each layer, and after a wrong password.
fn keyboard_shots() -> Vec<(String, Shot)> {
    let keyboard = |layer, typed, reveal, failed| Shot::Keyboard {
        layer,
        typed,
        reveal,
        failed,
    };
    vec![
        (
            "keyboard-lower".into(),
            keyboard(KeyLayer::Lower, TYPED_MASKED, false, false),
        ),
        (
            "keyboard-upper".into(),
            keyboard(KeyLayer::Upper, TYPED_SHOWN, true, false),
        ),
        (
            "keyboard-digits".into(),
            keyboard(KeyLayer::Digits, TYPED_SHOWN, true, false),
        ),
        (
            "keyboard-symbols".into(),
            keyboard(KeyLayer::Symbols, TYPED_SHOWN, true, false),
        ),
        (
            "keyboard-wrong-password".into(),
            keyboard(KeyLayer::Lower, TYPED_SHOWN, false, true),
        ),
    ]
}

fn build_shot(simulator: &mut Simulator, shot: &Shot) -> PageWrapper {
    simulator.set_wifi_state(WifiState::new());
    match shot {
        Shot::Page(page_id) => simulator.build_page(*page_id),
        Shot::SettingsScrolled => {
            let mut page = simulator.build_page(PageId::Settings);
            if let PageWrapper::Settings(settings) = &page {
                let list = settings.list().clone();
                scroll_to_end(&mut page, &list);
            }
            page
        }
        Shot::Wifi { state, scrolled } => {
            simulator.set_wifi_state(state.clone());
            let mut page = simulator.build_page(PageId::Wifi);
            if let (true, PageWrapper::Wifi(panel)) = (*scrolled, &page) {
                let list = panel.list().clone();
                scroll_to_end(&mut page, &list);
            }
            page
        }
        Shot::Keyboard {
            layer,
            typed,
            reveal,
            failed,
        } => keyboard_shot(simulator, *layer, typed, *reveal, *failed),
        Shot::Trend(sensor, window) => simulator.build_trend(*sensor, *window),
        Shot::Diagnostics { presses } => diagnostics_after(simulator, *presses),
        Shot::DisplaySettings(_) => simulator.build_page(PageId::DisplaySettings),
        Shot::DiagnosticsAfterPanic => {
            diagnostics_after(simulator, DiagnosticsPage::SECTION_COUNT - 1)
        }
    }
}

/// Drag `list` on `page` up until it is at its end, as a finger would.
fn scroll_to_end(page: &mut PageWrapper, list: &ScrollList) {
    let viewport = list.viewport();
    let x = viewport.center().x;
    let bottom = viewport.top_left.y + viewport.size.height as i32 - 1;
    let step = (viewport.size.height / 2) as i32;
    for _ in 0..SCROLL_STEPS {
        let press = touch(Point::new(x, bottom));
        let lifted = touch(Point::new(x, bottom - step));
        page.handle_touch(TouchEvent::Press(press));
        page.handle_touch(TouchEvent::Drag(lifted));
        page.handle_touch(TouchEvent::Release(lifted));
    }
}

fn touch(point: Point) -> TouchPoint {
    TouchPoint::new(point.x.max(0) as u16, point.y.max(0) as u16)
}

/// The keyboard for [`KEYBOARD_NETWORK`] after typing `typed` with its own
/// keys, ending on `layer`.
fn keyboard_shot(
    simulator: &mut Simulator,
    layer: KeyLayer,
    typed: &str,
    reveal: bool,
    failed: bool,
) -> PageWrapper {
    let name = mock_network(KEYBOARD_NETWORK);
    let mut page = simulator.build_page(PageId::WifiPassword(name));
    for ch in typed.chars() {
        let on = KeyLayer::ALL
            .into_iter()
            .find(|layer| layer.chars().contains(ch))
            .unwrap_or(KeyLayer::Lower);
        switch_layer(&mut page, on);
        press_key(&mut page, Key::Char(ch));
    }
    switch_layer(&mut page, layer);
    if reveal && let PageWrapper::WifiPassword(keyboard) = &page {
        let field = keyboard.field_center();
        page.handle_touch(TouchEvent::Press(touch(field)));
    }
    if failed {
        press_key(&mut page, Key::Join);
        let state = WifiState {
            link: LinkState::Failed {
                name,
                reason: JoinFailure::WrongPassword,
            },
            join_attempts: 1,
            ..WifiState::new()
        };
        page.on_event(&PageEvent::Wifi(Box::new(state)));
    }
    page
}

/// Press the shift and switch keys until the keyboard shows `layer`.
fn switch_layer(page: &mut PageWrapper, layer: KeyLayer) {
    let letters = |layer: KeyLayer| matches!(layer, KeyLayer::Lower | KeyLayer::Upper);
    for _ in 0..KeyLayer::ALL.len() {
        let PageWrapper::WifiPassword(keyboard) = &*page else {
            return;
        };
        let current = keyboard.layer();
        if current == layer {
            return;
        }
        let key = if letters(current) == letters(layer) {
            Key::Shift
        } else {
            Key::Switch
        };
        press_key(page, key);
    }
}

fn press_key(page: &mut PageWrapper, key: Key) {
    let PageWrapper::WifiPassword(keyboard) = &*page else {
        return;
    };
    if let Some(center) = keyboard.key_center(key) {
        page.handle_touch(TouchEvent::Press(touch(center)));
    }
}

/// The diagnostics page after `presses` presses in the middle of the panel.
fn diagnostics_after(simulator: &mut Simulator, presses: usize) -> PageWrapper {
    let center = simulator.profile().center();
    let point = TouchPoint::new(center.x as u16, center.y as u16);
    let mut page = simulator.build_page(PageId::Diagnostics);
    for _ in 0..presses {
        page.handle_touch(TouchEvent::Press(point));
    }
    page
}
