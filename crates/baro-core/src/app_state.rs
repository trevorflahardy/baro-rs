//! Application-wide state and error types for Baro
//!
//! This module provides the core application state container and error types
//! that are shared between the firmware and simulator. It is hardware-independent
//! and generic over the SPI device, delay, and time source types.

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::mutex::Mutex as AsyncMutex;
use embassy_sync::pubsub::PubSubChannel;
use log::{info, warn};
use thiserror_no_std::Error;

use crate::config::DeviceConfig;
use crate::storage::{
    accumulator::{
        EVENT_CHANNEL_CAPACITY, EVENT_PUBLISHERS, EVENT_SUBSCRIBERS, RollupAccumulator, RollupEvent,
    },
    manager::StorageManager,
};
use crate::wifi::Credentials;

/// Global pub-sub channel for rollup events
/// This allows the accumulator to publish events that multiple subscribers can listen to
pub static ROLLUP_CHANNEL: PubSubChannel<
    CriticalSectionRawMutex,
    RollupEvent,
    EVENT_CHANNEL_CAPACITY,
    EVENT_SUBSCRIBERS,
    EVENT_PUBLISHERS,
> = PubSubChannel::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppRunState {
    Uninitialized,
    WifiConnecting,
    WifiConnected,
    TimeSyncing,
    TimeKnown,
    SensorsRunning,
    Error,
}

/// Main application state container
///
/// This struct holds all the major components and state of the application.
/// It provides methods for initialization and access to hardware and sensor components.
pub struct AppState<'a, S, D, T>
where
    S: embedded_hal::spi::SpiDevice<u8>,
    D: embedded_hal::delay::DelayNs,
    T: embedded_sdmmc::TimeSource,
{
    pub run_state: AppRunState,
    pub time_known: bool,
    pub wifi_connected: bool,
    pub device_config: DeviceConfig,
    pub accumulator: Option<RollupAccumulator<'a>>,
    pub storage_manager: Option<StorageManager<S, D, T>>,
}

impl<'a, S, D, T> Default for AppState<'a, S, D, T>
where
    S: embedded_hal::spi::SpiDevice<u8>,
    D: embedded_hal::delay::DelayNs,
    T: embedded_sdmmc::TimeSource,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<'a, S, D, T> AppState<'a, S, D, T>
where
    S: embedded_hal::spi::SpiDevice<u8>,
    D: embedded_hal::delay::DelayNs,
    T: embedded_sdmmc::TimeSource,
{
    /// Create a new uninitialized app state
    pub fn new() -> Self {
        Self {
            run_state: AppRunState::Uninitialized,
            time_known: false,
            wifi_connected: false,
            device_config: DeviceConfig::default(),
            accumulator: None,
            storage_manager: None,
        }
    }

    /// Initialize the accumulator with a publisher from the global channel
    pub fn init_accumulator(&mut self) {
        let publisher = ROLLUP_CHANNEL
            .publisher()
            .expect("Failed to create publisher");
        self.accumulator = Some(RollupAccumulator::new(publisher));
    }

    /// Set the storage manager
    pub fn set_storage_manager(&mut self, storage_manager: StorageManager<S, D, T>) {
        self.storage_manager = Some(storage_manager);
    }

    /// Take the device configuration saved on the SD card, if there is a
    /// card and it holds one. Otherwise the configuration stays as it is.
    pub fn load_device_config(&mut self) {
        let Some(storage) = self.storage_manager.as_ref() else {
            return;
        };
        match storage.sd_card().load_device_config() {
            Ok(Some(config)) => {
                info!("Loaded settings from the SD card: {:?}", config);
                self.device_config = config;
            }
            Ok(None) => info!("No saved settings on the SD card; using the defaults"),
            Err(error) => warn!("Could not read settings from the SD card: {:?}", error),
        }
    }

    /// Change the device configuration and save it on the SD card. The
    /// configuration file is written with or without the time; without a
    /// card the change lasts until the next boot.
    pub fn set_device_config(&mut self, config: DeviceConfig) {
        if config == self.device_config {
            return;
        }
        self.device_config = config;
        let Some(storage) = self.storage_manager.as_ref() else {
            return;
        };
        match storage.sd_card().save_device_config(config) {
            Ok(()) => info!("Saved settings to the SD card: {:?}", config),
            Err(error) => warn!("Could not save settings to the SD card: {:?}", error),
        }
    }

    /// The Wi-Fi network saved on the SD card, if there is a card and it
    /// holds one.
    pub fn load_saved_network(&self) -> Option<Credentials> {
        let storage = self.storage_manager.as_ref()?;
        match storage.sd_card().load_network() {
            Ok(Some(network)) => {
                info!("Saved Wi-Fi network: {}", network.name.as_str());
                Some(network)
            }
            Ok(None) => {
                info!("No Wi-Fi network saved on the SD card");
                None
            }
            Err(error) => {
                warn!("Could not read the saved Wi-Fi network: {:?}", error);
                None
            }
        }
    }

    /// Save `network` on the SD card as the one to join by itself, or
    /// forget the saved one when `None`. Written with or without the time.
    /// Returns whether the card now holds it.
    pub fn save_network(&self, network: Option<&Credentials>) -> bool {
        let Some(storage) = self.storage_manager.as_ref() else {
            warn!("No SD card: the Wi-Fi network is kept until the next boot only");
            return false;
        };
        match storage.sd_card().save_network(network) {
            Ok(()) => {
                match network {
                    Some(network) => info!("Saved Wi-Fi network {}", network.name.as_str()),
                    None => info!("Forgot the saved Wi-Fi network"),
                }
                true
            }
            Err(error) => {
                warn!("Could not save the Wi-Fi network: {:?}", error);
                false
            }
        }
    }

    /// Get a reference to the accumulator
    pub fn accumulator(&self) -> Option<&RollupAccumulator<'a>> {
        self.accumulator.as_ref()
    }

    /// Get a mutable reference to the accumulator
    pub fn accumulator_mut(&mut self) -> Option<&mut RollupAccumulator<'a>> {
        self.accumulator.as_mut()
    }

    /// Get a reference to the storage manager
    pub fn storage_manager(&self) -> Option<&StorageManager<S, D, T>> {
        self.storage_manager.as_ref()
    }

    /// Get a mutable reference to the storage manager
    pub fn storage_manager_mut(&mut self) -> Option<&mut StorageManager<S, D, T>> {
        self.storage_manager.as_mut()
    }
}

pub type GlobalStateType<'a, S, D, T> = AsyncMutex<CriticalSectionRawMutex, AppState<'a, S, D, T>>;

/// WiFi subsystem error type
#[derive(Debug, Error)]
pub enum WifiError {
    #[error("WiFi initialization failed")]
    InitFailed,

    #[error("WiFi connection failed")]
    ConnectionFailed,

    #[error("WiFi configuration failed")]
    ConfigFailed,
}

/// Time synchronization error type
#[derive(Debug, Error)]
pub enum TimeSyncError {
    #[error("All NTP servers failed")]
    AllServersFailed,

    #[error("NTP response too short: {len} bytes")]
    ResponseTooShort { len: usize },
}

/// Top-level application error type
///
/// Wraps all sub-module error types with automatic `From` conversions,
/// enabling use of `?` operator across module boundaries.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("WiFi error: {0}")]
    Wifi(#[from] WifiError),

    #[error("Time sync error: {0}")]
    TimeSync(#[from] TimeSyncError),

    #[error("Storage error: {0}")]
    Storage(#[from] crate::storage::StorageError),

    #[error("Sensor error: {0}")]
    Sensor(#[from] crate::sensors::SensorError),
}
