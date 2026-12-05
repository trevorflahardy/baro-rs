//! Construction of pages from a [`PageId`].
//!
//! The firmware's display manager and the desktop simulator both need to turn
//! a navigation target into a concrete page laid out for the active display.
//! Keeping that mapping here means a new page, or a new display class, is
//! wired up once.

extern crate alloc;
use alloc::boxed::Box;

use crate::config::{HomePageMode, TemperatureUnit};
use crate::display_profile::{DisplayProfile, SizeClass};
use crate::pages::home::dial::DialPage;
use crate::pages::home::grid::HomeGridPage;
use crate::pages::home::outdoor::HomePage;
use crate::pages::monitor::MonitorPage;
use crate::pages::page::PageWrapper;
use crate::pages::settings::{DisplaySettingsPage, SettingsPage};
use crate::pages::trend::TrendPage;
use crate::pages::wifi_status::{WifiState, WifiStatusPage};
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::storage::TimeWindow;
use crate::ui::core::PageId;

/// Everything a page needs to be built for the current device state.
pub struct PageContext<'a> {
    /// Geometry of the panel the page will be drawn on.
    pub profile: DisplayProfile,
    /// Which dashboard the user picked for regular-size panels.
    pub home_page_mode: HomePageMode,
    /// Unit temperatures are shown in.
    pub temperature_unit: TemperatureUnit,
    /// Readings collected so far, so a new page starts populated.
    pub sensor_store: &'a SensorDataStore,
}

/// Sensor and default time window shown by a trend page id.
///
/// Returns `None` for ids that are not a concrete trend page.
pub const fn trend_page_spec(page_id: PageId) -> Option<(SensorType, TimeWindow)> {
    match page_id {
        PageId::TrendTemperature => Some((SensorType::Temperature, TimeWindow::FiveMinutes)),
        PageId::TrendHumidity => Some((SensorType::Humidity, TimeWindow::OneHour)),
        PageId::TrendCo2 => Some((SensorType::Co2, TimeWindow::ThirtyMinutes)),
        PageId::TrendLux => Some((SensorType::Lux, TimeWindow::ThirtyMinutes)),
        PageId::TrendPressure => Some((SensorType::Pressure, TimeWindow::OneHour)),
        _ => None,
    }
}

impl PageWrapper {
    /// Build the page for `page_id`.
    ///
    /// Trend pages are returned empty; the caller loads their history.
    /// Returns `None` for ids that have no page yet.
    pub fn create(page_id: PageId, context: &PageContext<'_>) -> Option<Self> {
        let is_compact = context.profile.size_class() == SizeClass::Compact;

        let page = match page_id {
            // A dashboard does not fit a compact panel: every home id is the dial.
            PageId::HomeDial => Self::dial(context),
            PageId::Home | PageId::HomeGrid if is_compact => Self::dial(context),
            PageId::Home => match context.home_page_mode {
                HomePageMode::Outdoor => {
                    let mut page = HomePage::new(context.profile);
                    page.init();
                    page.load_from_store(context.sensor_store);
                    Self::Home(Box::new(page))
                }
                HomePageMode::Home => Self::grid(context),
            },
            PageId::HomeGrid => Self::grid(context),
            PageId::Settings => {
                let mut page = SettingsPage::new(context.profile);
                page.init();
                Self::Settings(Box::new(page))
            }
            PageId::DisplaySettings => Self::DisplaySettings(Box::new(DisplaySettingsPage::new(
                context.profile,
                context.home_page_mode,
                context.temperature_unit,
            ))),
            PageId::Monitor => {
                let mut page = MonitorPage::new(context.profile);
                page.init();
                page.load_from_store(context.sensor_store);
                Self::Monitor(Box::new(page))
            }
            PageId::WifiStatus => Self::WifiStatus(Box::new(WifiStatusPage::new(
                context.profile,
                WifiState::Error,
            ))),
            PageId::TrendTemperature
            | PageId::TrendHumidity
            | PageId::TrendCo2
            | PageId::TrendLux
            | PageId::TrendPressure => {
                let (sensor, window) = trend_page_spec(page_id)?;
                Self::TrendPage(Box::new(TrendPage::new(context.profile, sensor, window)))
            }
            PageId::Graphs | PageId::TrendPage => return None,
        };
        Some(page)
    }

    fn dial(context: &PageContext<'_>) -> Self {
        let mut page = DialPage::new(context.profile);
        page.load_from_store(context.sensor_store);
        Self::HomeDial(Box::new(page))
    }

    fn grid(context: &PageContext<'_>) -> Self {
        let mut page = HomeGridPage::new(context.profile);
        page.load_from_store(context.sensor_store);
        Self::HomeGrid(Box::new(page))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::page::Page;

    /// Every id that builds a page of its own (home ids may become the dial).
    const PAGES_WITH_CONTENT: [PageId; 9] = [
        PageId::Settings,
        PageId::DisplaySettings,
        PageId::Monitor,
        PageId::WifiStatus,
        PageId::TrendTemperature,
        PageId::TrendHumidity,
        PageId::TrendCo2,
        PageId::TrendLux,
        PageId::TrendPressure,
    ];

    fn context(profile: DisplayProfile, store: &SensorDataStore) -> PageContext<'_> {
        PageContext {
            profile,
            home_page_mode: HomePageMode::Home,
            temperature_unit: TemperatureUnit::Celsius,
            sensor_store: store,
        }
    }

    #[test]
    fn compact_panels_always_get_the_dial() {
        let store = SensorDataStore::new();
        let context = context(DisplayProfile::ROUND_240, &store);
        for id in [PageId::Home, PageId::HomeGrid, PageId::HomeDial] {
            let page = PageWrapper::create(id, &context).expect("home pages exist");
            assert_eq!(page.id(), PageId::HomeDial);
        }
    }

    #[test]
    fn regular_panels_follow_the_home_mode() {
        let store = SensorDataStore::new();
        let context = context(DisplayProfile::rectangular(320, 240), &store);
        let page = PageWrapper::create(PageId::Home, &context).expect("home page exists");
        assert_eq!(page.id(), PageId::HomeGrid);
    }

    #[test]
    fn pages_are_laid_out_for_the_whole_panel() {
        let store = SensorDataStore::new();
        for profile in [
            DisplayProfile::rectangular(320, 240),
            DisplayProfile::ROUND_240,
            DisplayProfile::round(360),
        ] {
            let context = context(profile, &store);
            for id in PAGES_WITH_CONTENT {
                let page = PageWrapper::create(id, &context).expect("page exists");
                assert_eq!(page.bounds(), profile.bounds(), "{id:?} on {profile:?}");
            }
        }
    }

    #[test]
    fn unimplemented_ids_have_no_page() {
        let store = SensorDataStore::new();
        let context = context(DisplayProfile::rectangular(320, 240), &store);
        assert!(PageWrapper::create(PageId::Graphs, &context).is_none());
    }
}
