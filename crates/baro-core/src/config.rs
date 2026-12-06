use serde::{Deserialize, Serialize};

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

/// Device-level configuration that persists to SD card.
///
/// The encoding is positional (postcard), so a field can never simply be
/// removed: its bytes would be read as the next field.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DeviceConfig {
    /// One byte kept so configurations saved with an earlier layout still
    /// load. Its value is ignored.
    reserved: u8,
    pub temperature_unit: TemperatureUnit,
}

impl DeviceConfig {
    pub const fn new(temperature_unit: TemperatureUnit) -> Self {
        Self {
            reserved: 0,
            temperature_unit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device configuration as stored when the first byte selected a home
    /// page style (here its second option), followed by Fahrenheit.
    const SAVED_WITH_HOME_STYLE: [u8; 2] = [1, 1];

    #[test]
    fn configurations_saved_with_the_earlier_layout_still_load() {
        let config: DeviceConfig =
            postcard::from_bytes(&SAVED_WITH_HOME_STYLE).expect("old layout decodes");
        assert_eq!(config.temperature_unit, TemperatureUnit::Fahrenheit);
    }

    #[test]
    fn a_saved_configuration_keeps_its_length() {
        let mut buffer = [0u8; 8];
        let written =
            postcard::to_slice(&DeviceConfig::new(TemperatureUnit::Fahrenheit), &mut buffer)
                .expect("fits");
        assert_eq!(written.len(), SAVED_WITH_HOME_STYLE.len());
        assert_eq!(written[1], SAVED_WITH_HOME_STYLE[1]);
    }
}
