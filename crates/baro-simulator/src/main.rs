//! Desktop simulator for the baro-rs environmental instrumentation UI.
//!
//! Renders the exact `baro-core` pages for any display profile, using
//! synthetic sensor data so pages can be exercised without hardware. On round
//! profiles the pixels hidden by the bezel are painted with a hatched pattern
//! and mouse clicks there are ignored, so the window shows what the glass
//! shows.
//!
//! # Usage
//!
//! ```text
//! baro-simulator [--profile <name>] [--scale <n>] [--screenshots <dir>]
//!                [--missing <sensors>] [--intermittent <sensors>]
//!
//!   --profile round-240    240 px round panel
//!   --profile round-360    360 px round panel
//!   --profile round-<N>    any round panel
//!   --profile <W>x<H>      any rectangular panel (default 320x240)
//!   --scale <n>            window / screenshot pixel scale (default 2)
//!   --screenshots <dir>    write <dir>/<profile>-<page>.png for every page
//!                          and exit without opening a window
//!   --missing <sensors>    comma-separated sensors (temperature, humidity,
//!                          co2, lux, pressure) that never deliver a reading
//!   --intermittent <list>  sensors that drop out for the last 60 s of every
//!                          5 minutes and recover
//! ```
//!
//! # Key bindings (interactive mode)
//!
//! | Key | Action                                  |
//! |-----|-----------------------------------------|
//! | 1   | Home                                    |
//! | 2   | Temperature dial                        |
//! | 3   | Humidity dial                           |
//! | 4   | CO2 dial                                |
//! | 5   | Light dial                              |
//! | 6   | Pressure dial                           |
//! | T   | Trend of the dial on screen             |
//! | 7   | Settings                                |
//! | 8   | Display settings                        |
//! | 9   | Diagnostics                             |
//! | P   | Display and touch test pattern          |
//! | 0   | Wi-Fi panel                             |
//! | K   | Password keyboard (mock "Greenhouse")   |
//! | Q   | Quit                                    |
//!
//! Mouse clicks are forwarded as touch events; dragging scrolls lists. The
//! Wi-Fi panel scans a made-up set of networks; every secured one takes the
//! password `baro-sim-pass`, and any other password fails as wrong.

mod app;
mod bezel;
mod cli;
mod interactive;
mod mock;
mod screenshots;
mod wifi_mock;

use std::process::ExitCode;

use cli::{CliError, Mode, USAGE};

fn main() -> ExitCode {
    env_logger::init();

    let options = match cli::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(CliError::HelpRequested) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("error: {error}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };

    let result = match &options.mode {
        Mode::Interactive => interactive::run(&options.profile, options.scale, &options.faults),
        Mode::Screenshots(dir) => {
            screenshots::run(&options.profile, options.scale, dir, &options.faults)
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
