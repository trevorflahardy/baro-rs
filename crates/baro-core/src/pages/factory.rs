//! Construction of pages from a [`PageId`], and how pages lead to each other.
//!
//! The firmware's display manager and the desktop simulator both need to turn
//! a navigation target into a concrete page laid out for the active display,
//! and to know where "back" goes. Keeping both here means navigation is
//! written once and tested on the host.
//!
//! The page set is fixed: the face, a dial and a trend per sensor, and
//! settings with its panels.
//!
//! ```text
//! Home (face) -> Dial(sensor) -> Trend(sensor)
//!             -> Settings     -> Wifi -> WifiPassword(network)
//!                             -> DisplaySettings | Diagnostics | TestPattern
//! ```

extern crate alloc;
use alloc::boxed::Box;

use crate::config::{BrightnessLevel, TemperatureUnit};
use crate::display_profile::DisplayProfile;
use crate::pages::diagnostics::DiagnosticsPage;
use crate::pages::home::{DialPage, FacePage};
use crate::pages::page::PageWrapper;
use crate::pages::settings::{DisplaySettingsPage, SettingsPage};
use crate::pages::test_pattern::TestPatternPage;
use crate::pages::trend::TrendPage;
use crate::pages::wifi::{PasswordPage, WifiPage};
use crate::sensor_store::SensorDataStore;
use crate::sensors::SensorType;
use crate::storage::TimeWindow;
use crate::ui::core::PageId;

/// Everything a page needs to be built for the current device state.
pub struct PageContext<'a> {
    /// Geometry of the panel the page will be drawn on.
    pub profile: DisplayProfile,
    /// Unit temperatures are shown in.
    pub temperature_unit: TemperatureUnit,
    /// Brightness the panel is set to.
    pub brightness: BrightnessLevel,
    /// Readings collected so far, so a new page starts populated.
    pub sensor_store: &'a SensorDataStore,
}

/// The window a sensor's trend page opens on: short for readings that move
/// quickly, longer for those that drift.
pub const fn default_trend_window(sensor: SensorType) -> TimeWindow {
    match sensor {
        SensorType::Temperature => TimeWindow::FiveMinutes,
        SensorType::Co2 | SensorType::Lux => TimeWindow::ThirtyMinutes,
        SensorType::Humidity | SensorType::Pressure => TimeWindow::OneHour,
    }
}

/// Where "back" leads from `current`.
pub const fn back_target(current: PageId) -> PageId {
    match current {
        PageId::Trend(sensor) => PageId::Dial(sensor),
        PageId::WifiPassword(_) => PageId::Wifi,
        PageId::Wifi | PageId::DisplaySettings | PageId::Diagnostics | PageId::TestPattern => {
            PageId::Settings
        }
        PageId::Home | PageId::Dial(_) | PageId::Settings => PageId::Home,
    }
}

impl PageWrapper {
    /// Build the page for `page_id`.
    ///
    /// Trend pages are returned empty, on their sensor's default window; the
    /// caller loads their history.
    pub fn create(page_id: PageId, context: &PageContext<'_>) -> Self {
        match page_id {
            PageId::Home => {
                let mut page = FacePage::new(context.profile);
                page.load_from_store(context.sensor_store);
                Self::Home(Box::new(page))
            }
            PageId::Dial(sensor) => {
                let mut page = DialPage::new(context.profile, sensor);
                page.load_from_store(context.sensor_store);
                Self::Dial(Box::new(page))
            }
            PageId::Trend(sensor) => Self::trend(context, sensor, default_trend_window(sensor)),
            PageId::Settings => Self::Settings(Box::new(SettingsPage::new(context.profile))),
            PageId::DisplaySettings => Self::DisplaySettings(Box::new(DisplaySettingsPage::new(
                context.profile,
                context.temperature_unit,
                context.brightness,
            ))),
            PageId::Diagnostics => {
                let mut page = DiagnosticsPage::new(context.profile);
                page.load_from_store(context.sensor_store);
                Self::Diagnostics(Box::new(page))
            }
            PageId::TestPattern => {
                Self::TestPattern(Box::new(TestPatternPage::new(context.profile)))
            }
            PageId::Wifi => Self::Wifi(Box::new(WifiPage::new(context.profile))),
            PageId::WifiPassword(network) => {
                Self::WifiPassword(Box::new(PasswordPage::new(context.profile, network)))
            }
        }
    }

    /// An empty trend page for `sensor` over `window`.
    pub fn trend(context: &PageContext<'_>, sensor: SensorType, window: TimeWindow) -> Self {
        Self::TrendPage(Box::new(TrendPage::new(context.profile, sensor, window)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::page::Page;
    use crate::ui::core::{Action, TouchEvent, TouchPoint};
    use crate::wifi::NetworkName;

    const PROFILES: [DisplayProfile; 3] = [
        DisplayProfile::ROUND_466,
        DisplayProfile::ROUND_240,
        DisplayProfile::rectangular(320, 240),
    ];

    fn context(profile: DisplayProfile, store: &SensorDataStore) -> PageContext<'_> {
        PageContext {
            profile,
            temperature_unit: TemperatureUnit::Celsius,
            brightness: BrightnessLevel::default(),
            sensor_store: store,
        }
    }

    fn every_page_id() -> impl Iterator<Item = PageId> {
        let per_sensor = SensorType::ALL
            .iter()
            .flat_map(|sensor| [PageId::Dial(*sensor), PageId::Trend(*sensor)]);
        [
            PageId::Home,
            PageId::Settings,
            PageId::DisplaySettings,
            PageId::Diagnostics,
            PageId::TestPattern,
            PageId::Wifi,
            PageId::WifiPassword(NetworkName::truncated("Attic")),
        ]
        .into_iter()
        .chain(per_sensor)
    }

    #[test]
    fn every_id_builds_its_own_page_for_the_whole_panel() {
        let store = SensorDataStore::new();
        for profile in PROFILES {
            let context = context(profile, &store);
            for id in every_page_id() {
                let page = PageWrapper::create(id, &context);
                assert_eq!(page.id(), id, "{profile:?}");
                assert_eq!(page.bounds(), profile.bounds(), "{id:?} on {profile:?}");
            }
        }
    }

    #[test]
    fn back_always_ends_at_home() {
        for id in every_page_id() {
            let mut current = id;
            let mut steps = 0;
            while current != PageId::Home {
                current = back_target(current);
                steps += 1;
                assert!(steps <= 3, "{id:?} never reaches home");
            }
        }
    }

    /// Tap the middle of the panel, as a press followed by a release.
    fn tap_center(page: &mut PageWrapper, profile: DisplayProfile) -> Option<Action> {
        let center = profile.center();
        let point = TouchPoint::new(center.x as u16, center.y as u16);
        let pressed = page.handle_touch(TouchEvent::Press(point));
        pressed.or_else(|| page.handle_touch(TouchEvent::Release(point)))
    }

    #[test]
    fn a_sensor_is_reached_from_home_and_left_the_way_it_came() {
        let store = SensorDataStore::new();
        for profile in PROFILES {
            let context = context(profile, &store);
            for sensor in SensorType::ALL {
                let mut dial = PageWrapper::create(PageId::Dial(*sensor), &context);
                assert_eq!(
                    tap_center(&mut dial, profile),
                    Some(Action::NavigateToPage(PageId::Trend(*sensor))),
                    "{profile:?}"
                );
                let trend = PageWrapper::create(PageId::Trend(*sensor), &context);
                assert_eq!(back_target(trend.id()), PageId::Dial(*sensor));
                assert_eq!(back_target(dial.id()), PageId::Home);
            }
        }
    }
}
