//! Battery voltage measurement through a resistor divider on GPIO4.
//!
//! Every supported board senses the LiPo cell the same way: the cell feeds a
//! divider whose midpoint is ADC1 channel 3 (GPIO4). Only the divider ratio
//! differs, so each board passes its own [`SenseDivider`].

use baro_core::power::BatteryStatus;
use esp_hal::Blocking;
use esp_hal::analog::adc::{Adc, AdcCalCurve, AdcConfig, AdcPin, Attenuation};
use esp_hal::peripherals::{ADC1, GPIO4};

/// Samples averaged per battery reading to smooth ADC noise.
const BATTERY_SAMPLE_COUNT: u32 = 16;

/// The divider between the cell and the sense pin.
///
/// `top` sits between the cell and the pin, `bottom` between the pin and
/// ground. Both are in the same unit; only their ratio is used.
#[derive(Debug, Clone, Copy)]
pub struct SenseDivider {
    pub top: u32,
    pub bottom: u32,
}

/// Battery voltage measurement on ADC1 / GPIO4.
pub struct BatteryGauge {
    adc: Adc<'static, ADC1<'static>, Blocking>,
    pin: AdcPin<GPIO4<'static>, ADC1<'static>, AdcCalCurve<ADC1<'static>>>,
    divider: SenseDivider,
}

impl BatteryGauge {
    pub(crate) fn new(adc1: ADC1<'static>, sense: GPIO4<'static>, divider: SenseDivider) -> Self {
        let mut config = AdcConfig::new();
        // 11 dB (the ESP-IDF "12 dB" setting) covers the divided range of a
        // full 4.2 V cell for the dividers in use.
        let pin =
            config.enable_pin_with_cal::<_, AdcCalCurve<ADC1<'static>>>(sense, Attenuation::_11dB);
        Self {
            adc: Adc::new(adc1, config),
            pin,
            divider,
        }
    }

    /// Measure the cell; `None` when no battery is connected.
    pub async fn read(&mut self) -> Option<BatteryStatus> {
        let mut total_millivolts: u32 = 0;
        for _ in 0..BATTERY_SAMPLE_COUNT {
            // The curve calibration scheme reports millivolts at the pin.
            total_millivolts += u32::from(self.adc.read_blocking(&mut self.pin));
        }
        let sense_millivolts = total_millivolts / BATTERY_SAMPLE_COUNT;
        BatteryStatus::from_divider_millivolts(
            u16::try_from(sense_millivolts).unwrap_or(u16::MAX),
            self.divider.top,
            self.divider.bottom,
        )
    }
}
