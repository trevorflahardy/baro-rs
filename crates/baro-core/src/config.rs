use serde::{Deserialize, Deserializer, Serialize};

#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(bound(deserialize = "'de: 'a"))]
pub struct Config<'a> {
    pub internet: InternetConfig<'a>,
    pub device: DeviceConfig,
}

#[derive(Serialize, Deserialize, Debug, Default)]
pub struct InternetConfig<'a> {
    pub ssid: &'a str,
    pub password: &'a str,
}

/// Temperature display unit
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TemperatureUnit {
    #[default]
    Celsius,
    Fahrenheit,
}

impl TemperatureUnit {
    /// Convert a Celsius value to this unit
    pub fn convert(self, celsius: f32) -> f32 {
        match self {
            Self::Celsius => celsius,
            Self::Fahrenheit => celsius * 9.0 / 5.0 + 32.0,
        }
    }

    /// Display suffix
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Celsius => "C",
            Self::Fahrenheit => "F",
        }
    }

    /// Unit label with degree symbol
    pub const fn unit_label(self) -> &'static str {
        match self {
            Self::Celsius => "°C",
            Self::Fahrenheit => "°F",
        }
    }
}

const LOWEST_PANEL_VALUE: u8 = 32;
const LOW_PANEL_VALUE: u8 = 64;
const MEDIUM_PANEL_VALUE: u8 = 112;
const HIGH_PANEL_VALUE: u8 = 176;
const FULL_PANEL_VALUE: u8 = u8::MAX;

/// How bright the panel is. The user picks a level by hand; nothing changes
/// it on its own.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum BrightnessLevel {
    Lowest,
    Low,
    Medium,
    High,
    #[default]
    Full,
}

impl BrightnessLevel {
    /// Every level, dimmest first.
    pub const ALL: [Self; 5] = [
        Self::Lowest,
        Self::Low,
        Self::Medium,
        Self::High,
        Self::Full,
    ];

    /// What the panel is set to for this level, on a scale where 0 is off
    /// and `u8::MAX` is full brightness. No level turns the panel off. The
    /// steps widen towards the top because the eye tells dim levels apart
    /// more easily than bright ones.
    pub const fn panel_value(self) -> u8 {
        match self {
            Self::Lowest => LOWEST_PANEL_VALUE,
            Self::Low => LOW_PANEL_VALUE,
            Self::Medium => MEDIUM_PANEL_VALUE,
            Self::High => HIGH_PANEL_VALUE,
            Self::Full => FULL_PANEL_VALUE,
        }
    }

    /// Position in [`Self::ALL`].
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The next brighter level, or `None` at full brightness.
    pub fn brighter(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    /// The next dimmer level, or `None` at the lowest.
    pub fn dimmer(self) -> Option<Self> {
        Self::ALL.get(self.index().checked_sub(1)?).copied()
    }
}

/// Reads a field that configurations saved before it existed do not have:
/// when it cannot be read, it takes its default.
fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(T::deserialize(deserializer).unwrap_or_default())
}

/// Device-level configuration that persists to SD card.
///
/// The encoding is positional (postcard), so a field can never simply be
/// removed: its bytes would be read as the next field. New fields go at the
/// end and are read with [`or_default`], so shorter saved configurations
/// still load.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DeviceConfig {
    /// One byte kept so configurations saved with an earlier layout still
    /// load. Its value is ignored.
    reserved: u8,
    pub temperature_unit: TemperatureUnit,
    #[serde(deserialize_with = "or_default")]
    pub brightness: BrightnessLevel,
}

/// Most bytes a saved [`Config`] may take in its file.
pub const CONFIG_FILE_MAX_BYTES: usize = 128;

/// The device configuration in the bytes of a saved [`Config`] file, or
/// `None` when they are not one (an empty, cut-off or damaged file).
pub fn saved_device_config(saved: &[u8]) -> Option<DeviceConfig> {
    postcard::from_bytes::<Config>(saved)
        .ok()
        .map(|config| config.device)
}

/// The bytes of a [`Config`] file that holds `device`, written into
/// `buffer`. Everything else `saved` holds is kept; when `saved` is not a
/// configuration the rest takes its defaults.
pub fn with_device_config<'b>(
    saved: &[u8],
    device: DeviceConfig,
    buffer: &'b mut [u8; CONFIG_FILE_MAX_BYTES],
) -> Result<&'b [u8], postcard::Error> {
    let mut config: Config = postcard::from_bytes(saved).unwrap_or_default();
    config.device = device;
    let written = postcard::to_slice(&config, buffer)?;
    Ok(written)
}

impl DeviceConfig {
    pub const fn new(temperature_unit: TemperatureUnit, brightness: BrightnessLevel) -> Self {
        Self {
            reserved: 0,
            temperature_unit,
            brightness,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device configuration as stored when the first byte selected a home
    /// page style (here its second option), followed by Fahrenheit.
    const SAVED_WITH_HOME_STYLE: [u8; 2] = [1, 1];

    /// Dimmest panel value a level may use: a tenth of full brightness,
    /// below which the panel is hard to read in a lit room.
    const MIN_VISIBLE_PANEL_VALUE: u8 = u8::MAX / 10;

    /// Bytes of a saved device configuration: one per field.
    const SAVED_LENGTH_BYTES: usize = 3;

    #[test]
    fn configurations_saved_with_the_earlier_layout_still_load() {
        let config: DeviceConfig =
            postcard::from_bytes(&SAVED_WITH_HOME_STYLE).expect("old layout decodes");
        assert_eq!(config.temperature_unit, TemperatureUnit::Fahrenheit);
        assert_eq!(config.brightness, BrightnessLevel::Full);
    }

    #[test]
    fn a_saved_configuration_starts_with_the_earlier_layout() {
        let mut buffer = [0u8; 8];
        let config = DeviceConfig::new(TemperatureUnit::Fahrenheit, BrightnessLevel::Low);
        let written = postcard::to_slice(&config, &mut buffer).expect("fits");
        assert_eq!(written.len(), SAVED_LENGTH_BYTES);
        assert_eq!(written[1], SAVED_WITH_HOME_STYLE[1]);
    }

    #[test]
    fn a_saved_configuration_loads_as_it_was_saved() {
        let mut buffer = [0u8; 8];
        for brightness in BrightnessLevel::ALL {
            let config = DeviceConfig::new(TemperatureUnit::Fahrenheit, brightness);
            let written = postcard::to_slice(&config, &mut buffer).expect("fits");
            assert_eq!(postcard::from_bytes::<DeviceConfig>(written), Ok(config));
        }
    }

    /// A configuration file holding `device` and nothing else.
    fn file_with(device: DeviceConfig) -> ([u8; CONFIG_FILE_MAX_BYTES], usize) {
        let mut buffer = [0u8; CONFIG_FILE_MAX_BYTES];
        let length = with_device_config(&[], device, &mut buffer)
            .expect("fits")
            .len();
        (buffer, length)
    }

    #[test]
    fn a_saved_file_gives_back_the_device_configuration() {
        let device = DeviceConfig::new(TemperatureUnit::Fahrenheit, BrightnessLevel::Low);
        let (file, length) = file_with(device);
        assert_eq!(saved_device_config(&file[..length]), Some(device));
    }

    #[test]
    fn a_file_that_is_empty_or_damaged_holds_no_configuration() {
        assert_eq!(saved_device_config(&[]), None);
        let (mut file, length) = file_with(DeviceConfig::default());
        let temperature_unit_at = length - 2;
        file[temperature_unit_at] = u8::MAX;
        assert_eq!(saved_device_config(&file[..length]), None);
    }

    #[test]
    fn a_file_saved_before_brightness_existed_loads_at_full_brightness() {
        let device = DeviceConfig::new(TemperatureUnit::Fahrenheit, BrightnessLevel::Lowest);
        let (file, length) = file_with(device);
        let without_brightness = &file[..length - 1];
        let loaded = saved_device_config(without_brightness).expect("still a configuration");
        assert_eq!(loaded.temperature_unit, TemperatureUnit::Fahrenheit);
        assert_eq!(loaded.brightness, BrightnessLevel::Full);
    }

    #[test]
    fn saving_keeps_the_rest_of_the_file() {
        let saved = Config {
            internet: InternetConfig {
                ssid: "network",
                password: "secret",
            },
            device: DeviceConfig::default(),
        };
        let mut before = [0u8; CONFIG_FILE_MAX_BYTES];
        let before = postcard::to_slice(&saved, &mut before).expect("fits");

        let device = DeviceConfig::new(TemperatureUnit::Fahrenheit, BrightnessLevel::Medium);
        let mut after = [0u8; CONFIG_FILE_MAX_BYTES];
        let after = with_device_config(before, device, &mut after).expect("fits");

        let loaded: Config = postcard::from_bytes(after).expect("a configuration");
        assert_eq!(loaded.internet.ssid, "network");
        assert_eq!(loaded.internet.password, "secret");
        assert_eq!(loaded.device, device);
    }

    #[test]
    fn the_panel_is_at_full_brightness_by_default() {
        assert_eq!(DeviceConfig::default().brightness, BrightnessLevel::Full);
        assert_eq!(BrightnessLevel::Full.panel_value(), u8::MAX);
    }

    #[test]
    fn every_level_is_brighter_than_the_one_before_and_none_is_off() {
        let values = BrightnessLevel::ALL.map(BrightnessLevel::panel_value);
        assert!(values.is_sorted_by(|dimmer, brighter| dimmer < brighter));
        assert!(values[0] >= MIN_VISIBLE_PANEL_VALUE);
    }

    #[test]
    fn levels_step_one_at_a_time_and_stop_at_both_ends() {
        assert_eq!(BrightnessLevel::Lowest.dimmer(), None);
        assert_eq!(BrightnessLevel::Full.brighter(), None);
        assert_eq!(
            BrightnessLevel::Medium.brighter(),
            Some(BrightnessLevel::High)
        );
        assert_eq!(BrightnessLevel::Medium.dimmer(), Some(BrightnessLevel::Low));
        for (index, level) in BrightnessLevel::ALL.iter().enumerate() {
            assert_eq!(level.index(), index);
        }
    }
}
