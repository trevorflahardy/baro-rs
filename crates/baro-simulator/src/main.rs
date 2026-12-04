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
//!
//!   --profile cores3       320x240 rectangle (default, M5Stack CoreS3 SE)
//!   --profile round-240    240 px round GC9A01 (rev A board)
//!   --profile round-360    360 px round panel
//!   --profile round-<N>    any round panel
//!   --profile <W>x<H>      any rectangular panel, e.g. 480x320
//!   --scale <n>            window / screenshot pixel scale (default 2)
//!   --screenshots <dir>    write <dir>/<profile>-<page>.png for every page
//!                          and exit without opening a window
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
        Mode::Interactive => interactive::run(&options.profile, options.scale),
        Mode::Screenshots(dir) => screenshots::run(&options.profile, options.scale, dir),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
