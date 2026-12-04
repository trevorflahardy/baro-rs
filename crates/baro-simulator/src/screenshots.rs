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

use baro_core::config::HomePageMode;
use baro_core::pages::{Page, PageWrapper, WifiState, WifiStatusPage};
use baro_core::sensors::SensorType;
use baro_core::ui::PageId;

use crate::app::{Simulator, SimulatorError};
use crate::cli::NamedProfile;

/// Mock clock start for screenshots: 2025-12-04 00:00:00 UTC.
const SCREENSHOT_EPOCH_SECS: u64 = 1_764_806_400;

/// Live readings delivered to each page after it is built.
const LIVE_SAMPLES_PER_SHOT: u32 = 3;

/// Simulated seconds between those readings (the firmware's sensor period).
const LIVE_SAMPLE_STEP_SECS: u64 = 10;

/// One page state to capture.
enum Shot {
    Wifi(WifiState),
    Home(HomePageMode),
    Dial(SensorType),
    Page(PageId),
}

/// Every page state worth reviewing, with its file-name suffix.
fn shot_list() -> Vec<(String, Shot)> {
    let mut shots = vec![
        ("wifi-connecting".into(), Shot::Wifi(WifiState::Connecting)),
        ("wifi-error".into(), Shot::Wifi(WifiState::Error)),
        ("home-outdoor".into(), Shot::Home(HomePageMode::Outdoor)),
        ("home-grid".into(), Shot::Home(HomePageMode::Home)),
    ];
    for sensor in SensorType::ALL {
        shots.push((
            format!("dial-{}", sensor_slug(*sensor)),
            Shot::Dial(*sensor),
        ));
    }
    shots.extend([
        ("settings".into(), Shot::Page(PageId::Settings)),
        (
            "display-settings".into(),
            Shot::Page(PageId::DisplaySettings),
        ),
        ("monitor".into(), Shot::Page(PageId::Monitor)),
    ]);
    for (sensor, page_id) in [
        (SensorType::Temperature, PageId::TrendTemperature),
        (SensorType::Humidity, PageId::TrendHumidity),
        (SensorType::Co2, PageId::TrendCo2),
        (SensorType::Lux, PageId::TrendLux),
        (SensorType::Pressure, PageId::TrendPressure),
    ] {
        shots.push((
            format!("trend-{}", sensor_slug(sensor)),
            Shot::Page(page_id),
        ));
    }
    shots
}

fn sensor_slug(sensor: SensorType) -> &'static str {
    match sensor {
        SensorType::Temperature => "temperature",
        SensorType::Humidity => "humidity",
        SensorType::Co2 => "co2",
        SensorType::Lux => "lux",
        SensorType::Pressure => "pressure",
    }
}

/// Render every page for `profile` into `dir`.
pub fn run(profile: &NamedProfile, scale: u32, dir: &Path) -> Result<(), SimulatorError> {
    fs::create_dir_all(dir).map_err(|e| SimulatorError::Screenshot(e.to_string()))?;
    let mut simulator = Simulator::new(profile.profile, SCREENSHOT_EPOCH_SECS)?;
    let mut display = SimulatorDisplay::<Rgb565>::new(profile.profile.size());
    let output_settings = OutputSettingsBuilder::new().scale(scale).build();

    for (name, shot) in shot_list() {
        let page = build_shot(&mut simulator, &shot)?;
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

fn build_shot(simulator: &mut Simulator, shot: &Shot) -> Result<PageWrapper, SimulatorError> {
    match shot {
        Shot::Wifi(state) => {
            let bounds = simulator.profile().content_bounds();
            let mut page = PageWrapper::WifiStatus(Box::new(WifiStatusPage::new(bounds, *state)));
            simulator.prepare(&mut page);
            Ok(page)
        }
        Shot::Home(mode) => {
            simulator.set_home_page_mode(*mode);
            build(simulator, PageId::Home)
        }
        Shot::Dial(sensor) => {
            let mut page = build(simulator, PageId::HomeDial)?;
            if let PageWrapper::HomeDial(dial) = &mut page {
                dial.select(*sensor);
            }
            Ok(page)
        }
        Shot::Page(page_id) => build(simulator, *page_id),
    }
}

fn build(simulator: &mut Simulator, page_id: PageId) -> Result<PageWrapper, SimulatorError> {
    simulator
        .build_page(page_id)
        .ok_or(SimulatorError::PageUnavailable(page_id))
}
