//! Command-line parsing for the simulator.
//!
//! Arguments are hand-parsed from `std::env::args` to avoid pulling in an
//! argument-parsing dependency for three flags.

use std::fmt;
use std::path::PathBuf;

use baro_core::display_profile::DisplayProfile;

/// Usage text printed for `--help` and after argument errors.
pub const USAGE: &str = "\
Usage: baro-simulator [--profile <name>] [--scale <n>] [--screenshots <dir>]

Options:
  --profile <name>     Display to simulate (default: cores3)
                         cores3      320x240 rectangular (M5Stack CoreS3 SE)
                         round-240   240 px round GC9A01 (rev A board)
                         round-360   360 px round panel
                         round-<N>   any round panel, N px in diameter
                         <W>x<H>     any rectangular panel, e.g. 480x320
  --scale <n>          Pixel scale of the window / screenshots (default: 2)
  --screenshots <dir>  Render every page to <dir>/<profile>-<page>.png and exit
                       without opening a window
  -h, --help           Show this help";

/// Profile used when `--profile` is not given.
const DEFAULT_PROFILE_NAME: &str = "cores3";

/// Pixel scale used when `--scale` is not given.
const DEFAULT_SCALE: u32 = 2;

/// Largest accepted `--scale`; anything bigger produces unwieldy windows.
const MAX_SCALE: u32 = 8;

/// Smallest panel side accepted, in pixels; the UI is not meant for less.
const MIN_PANEL_SIDE_PX: u16 = 64;

/// Largest panel side accepted, in pixels.
const MAX_PANEL_SIDE_PX: u16 = 2048;

/// Prefix of the `round-<N>` profile form.
const ROUND_PREFIX: &str = "round-";

/// Separator of the `<W>x<H>` profile form.
const RECT_SEPARATOR: char = 'x';

/// A display profile together with the name used for it in file names.
#[derive(Debug, Clone)]
pub struct NamedProfile {
    pub name: String,
    pub profile: DisplayProfile,
}

/// What the simulator should do once started.
#[derive(Debug, Clone)]
pub enum Mode {
    /// Open an SDL window and run interactively.
    Interactive,
    /// Render every page to PNG files in the given directory, then exit.
    Screenshots(PathBuf),
}

/// Parsed command line.
#[derive(Debug, Clone)]
pub struct Options {
    pub profile: NamedProfile,
    pub scale: u32,
    pub mode: Mode,
}

/// Reasons the command line could not be turned into [`Options`].
#[derive(Debug)]
pub enum CliError {
    /// `--help` was requested; not a failure.
    HelpRequested,
    MissingValue(&'static str),
    UnknownArgument(String),
    InvalidProfile(String),
    InvalidScale(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HelpRequested => write!(f, "help requested"),
            Self::MissingValue(flag) => write!(f, "{flag} needs a value"),
            Self::UnknownArgument(arg) => write!(f, "unknown argument '{arg}'"),
            Self::InvalidProfile(name) => write!(
                f,
                "invalid profile '{name}' (sides must be {MIN_PANEL_SIDE_PX}-{MAX_PANEL_SIDE_PX} px)"
            ),
            Self::InvalidScale(value) => {
                write!(f, "invalid scale '{value}' (expected 1-{MAX_SCALE})")
            }
        }
    }
}

/// Parse the arguments that follow the program name.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Options, CliError> {
    let mut profile_name = String::from(DEFAULT_PROFILE_NAME);
    let mut scale = DEFAULT_SCALE;
    let mut mode = Mode::Interactive;

    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Err(CliError::HelpRequested),
            "--profile" => {
                profile_name = args.next().ok_or(CliError::MissingValue("--profile"))?;
            }
            "--scale" => {
                let value = args.next().ok_or(CliError::MissingValue("--scale"))?;
                scale = parse_scale(&value)?;
            }
            "--screenshots" => {
                let dir = args.next().ok_or(CliError::MissingValue("--screenshots"))?;
                mode = Mode::Screenshots(PathBuf::from(dir));
            }
            _ => return Err(CliError::UnknownArgument(arg)),
        }
    }

    Ok(Options {
        profile: parse_profile(&profile_name)?,
        scale,
        mode,
    })
}

fn parse_scale(value: &str) -> Result<u32, CliError> {
    match value.parse::<u32>() {
        Ok(scale) if (1..=MAX_SCALE).contains(&scale) => Ok(scale),
        _ => Err(CliError::InvalidScale(value.to_string())),
    }
}

/// Turn a profile name into a [`DisplayProfile`] and its canonical name.
pub fn parse_profile(name: &str) -> Result<NamedProfile, CliError> {
    let invalid = || CliError::InvalidProfile(name.to_string());
    let lower = name.to_ascii_lowercase();

    let profile = if lower == DEFAULT_PROFILE_NAME {
        DisplayProfile::CORES3
    } else if let Some(diameter) = lower.strip_prefix(ROUND_PREFIX) {
        DisplayProfile::round(parse_side(diameter).ok_or_else(invalid)?)
    } else if let Some((width, height)) = lower.split_once(RECT_SEPARATOR) {
        let width = parse_side(width).ok_or_else(invalid)?;
        let height = parse_side(height).ok_or_else(invalid)?;
        DisplayProfile::rectangular(width, height)
    } else {
        return Err(invalid());
    };

    Ok(NamedProfile {
        name: lower,
        profile,
    })
}

fn parse_side(text: &str) -> Option<u16> {
    text.parse::<u16>()
        .ok()
        .filter(|side| (MIN_PANEL_SIDE_PX..=MAX_PANEL_SIDE_PX).contains(side))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn defaults_to_cores3_interactive() {
        let options = parse(args(&[])).expect("no arguments is valid");
        assert_eq!(options.profile.profile, DisplayProfile::CORES3);
        assert_eq!(options.scale, DEFAULT_SCALE);
        assert!(matches!(options.mode, Mode::Interactive));
    }

    #[test]
    fn parses_named_and_generic_profiles() {
        let round = parse_profile("round-240").expect("round-240 is valid");
        assert_eq!(round.profile, DisplayProfile::ROUND_240);
        let rect = parse_profile("480x320").expect("480x320 is valid");
        assert_eq!(rect.profile, DisplayProfile::rectangular(480, 320));
        assert_eq!(rect.name, "480x320");
    }

    #[test]
    fn rejects_bad_profiles() {
        for name in ["round-", "round-10", "320x", "x240", "big", "99999x240"] {
            assert!(parse_profile(name).is_err(), "{name} should be rejected");
        }
    }

    #[test]
    fn parses_screenshot_mode() {
        let options = parse(args(&["--profile", "round-360", "--screenshots", "out"]))
            .expect("valid arguments");
        assert_eq!(options.profile.profile, DisplayProfile::round(360));
        assert!(
            matches!(options.mode, Mode::Screenshots(dir) if dir.as_path() == std::path::Path::new("out"))
        );
    }
}
