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
//! | 0   | Pressure trend                          |
//! | 1   | Home (mode-aware; the dial when compact)|
//! | 2   | Temperature trend                       |
//! | 3   | Humidity trend                          |
//! | 4   | CO2 trend                               |
//! | 5   | Lux trend                               |
//! | 6   | Settings page                           |
//! | 7   | WiFi status                             |
//! | 8   | Home Grid page                          |
//! | 9   | Monitor page                            |
//! | D   | Dial home page                          |
//! | Q   | Quit                                    |
//!
//! Mouse clicks are forwarded as touch events.

mod app;
mod bezel;
mod cli;
mod interactive;
mod mock;
mod screenshots;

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
