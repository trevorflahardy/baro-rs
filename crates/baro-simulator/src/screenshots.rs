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
use baro_core::pages::{DiagnosticsPage, Page, PageWrapper, WifiState, WifiStatusPage};
use baro_core::sensors::SensorType;
use baro_core::storage::TimeWindow;
use baro_core::ui::{PageId, TouchEvent, TouchPoint};

use crate::app::{Simulator, SimulatorError};
use crate::cli::{NamedProfile, sensor_slug};
use crate::mock::{MOCK_PANIC_MESSAGE, SensorFaults};

/// Mock clock start for screenshots: 2025-12-04 00:00:00 UTC.
const SCREENSHOT_EPOCH_SECS: u64 = 1_764_806_400;

/// Live readings delivered to each page after it is built.
const LIVE_SAMPLES_PER_SHOT: u32 = 3;

/// Simulated seconds between those readings (the firmware's sensor period).
const LIVE_SAMPLE_STEP_SECS: u64 = 10;

/// One page state to capture.
enum Shot {
    Wifi(WifiState),
    Page(PageId),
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
        ("wifi-connecting".into(), Shot::Wifi(WifiState::Connecting)),
        ("wifi-error".into(), Shot::Wifi(WifiState::Error)),
        ("home".into(), Shot::Page(PageId::Home)),
        ("settings".into(), Shot::Page(PageId::Settings)),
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

fn build_shot(simulator: &mut Simulator, shot: &Shot) -> PageWrapper {
    match shot {
        Shot::Wifi(state) => {
            let profile = simulator.profile();
            let mut page = PageWrapper::WifiStatus(Box::new(WifiStatusPage::new(profile, *state)));
            simulator.prepare(&mut page);
            page
        }
        Shot::Page(page_id) => simulator.build_page(*page_id),
        Shot::Trend(sensor, window) => simulator.build_trend(*sensor, *window),
        Shot::Diagnostics { presses } => diagnostics_after(simulator, *presses),
        Shot::DisplaySettings(_) => simulator.build_page(PageId::DisplaySettings),
        Shot::DiagnosticsAfterPanic => {
            diagnostics_after(simulator, DiagnosticsPage::SECTION_COUNT - 1)
        }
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
