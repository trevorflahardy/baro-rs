// cSpell: disable
#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
// Note: large_stack_frames warnings are expected in async embassy tasks
// due to Future state machines. These are monitored but not denied.

extern crate alloc;

use alloc::boxed::Box;
use core::fmt::Write as _;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, Ordering};

use baro_core::audio::{Sound, request_sound};
use baro_core::diagnostics::{
    DEVICE_STATUS, HeapUsage, Heartbeat, MotionReading, PanicMessage, PanicText, ResetCause,
    SdCardState, SensorCount, TimeFix, TimeSource, WifiLink,
};
use baro_core::display_manager::{
    DisplayManager, DisplayRequest, get_display_receiver, get_display_sender,
};
use baro_core::sensors::SensorType;
use baro_core::storage::{MAX_SENSORS, RawSample, manager::StorageManager, sd_card::SdCardManager};
use baro_core::ui::core::PageId;
use baro_core::ui::{TouchEvent, TouchPoint};
use baro_firmware::app_state::{
    AppRunState, AppState, GlobalStateType, ROLLUP_CHANNEL, SensorsState,
};
use baro_firmware::board::{self, BatteryGauge, DISPLAY_PROFILE, I2cBus, Imu, SdCardSpi, Touch};
use baro_firmware::board_resources;
use baro_firmware::crash;
#[cfg(feature = "debug-mailbox")]
use baro_firmware::debug_mailbox;
use baro_firmware::drivers::max98357a::Max98357a;
use baro_firmware::frame_dump;
use baro_firmware::i2c_scan;
use baro_firmware::ntp::udp_time_sync;
use baro_firmware::time_source::SimpleTimeSource;
use baro_firmware::touch::TouchInput;
use baro_firmware::voice;
use baro_firmware::wifi_secrets;
use embassy_executor::Spawner;
use embassy_net::{Config as EmbassyNetConfig, Runner, StackResources};
use embassy_sync::mutex::Mutex as AsyncMutex;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use esp_hal::system::{reset_reason, software_reset};
use esp_hal::{clock::CpuClock, rng::Rng, timer::timg::TimerGroup};
use esp_radio::wifi::sta::StationConfig;
use esp_radio::wifi::{
    AuthenticationMethodConfig, Config as WifiConfig, Interface, Password, Ssid, WifiController,
};
use log::{debug, error, info, warn};
use static_cell::StaticCell;

// ====== Concrete Type Definitions for App State ======
// These concrete types are required because embassy tasks cannot use generics or `impl Trait`

/// Type alias for the delay implementation used throughout the app
type DelayImpl = esp_hal::delay::Delay;

/// Type alias for the concrete global state type
type ConcreteGlobalStateType = GlobalStateType<'static, SdCardSpi, DelayImpl, SimpleTimeSource>;

/// Firmware version: the workspace version in the root `Cargo.toml`. The same
/// value is in the image's app descriptor (`esp_app_desc!`).
const FIRMWARE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Heap carved out of internal RAM; the framebuffer and other large
/// allocations land in PSRAM.
///
/// The radio alone takes about 47 KB of internal RAM when it starts and 9 KB
/// more once it is connected, and small allocations fill internal RAM before
/// PSRAM.
const INTERNAL_HEAP_BYTES: usize = 74_000;

/// Second internal heap, in the RAM the bootloader used and nothing else
/// claims after boot (73 744 bytes on the ESP32-S3).
const RECLAIMED_HEAP_BYTES: usize = 72_000;

/// Timestamp of the first reading when the time is unknown: readings are
/// then counted in seconds from boot.
const BOOT_TIME_SECS: u32 = 0;

/// Internal RAM that should stay free: room for the radio and DMA buffers,
/// which cannot live in PSRAM. The heartbeat warns below it.
const INTERNAL_FREE_MINIMUM_BYTES: u32 = 24 * 1024;

/// Sockets available to the network stack.
const NET_SOCKET_COUNT: usize = 8;

/// How often the link state is checked while waiting for it to come up.
const LINK_POLL_INTERVAL_MS: u64 = 1000;

/// Settling time after DHCP completes before the stack is used.
const NETWORK_SETTLE_MS: u64 = 500;

/// Period of the sensor read cycle; also the timestamp step per sample.
const SENSOR_READ_INTERVAL_SECS: u32 = 10;

/// Period of the battery measurement.
const BATTERY_POLL_INTERVAL_SECS: u64 = 30;

/// How often uptime, heap and link state are refreshed for the diagnostics
/// page.
const STATUS_REFRESH_INTERVAL_SECS: u64 = 5;

/// How often the heartbeat line is logged. A heartbeat that stops arriving
/// means the device hung.
const HEARTBEAT_INTERVAL_SECS: u64 = 60;

/// Period of the touch controller poll.
const TOUCH_POLL_INTERVAL_MS: u64 = 5;

/// How often the motion sensor is read. A reading is one short transfer on
/// the shared bus.
const MOTION_READ_INTERVAL_MS: u64 = 250;

/// Longest a motion reading may take, the bus being shared, before it is
/// given up and the reading shown as missing.
const MOTION_READ_TIMEOUT_MS: u64 = 1_000;

/// Minimum idle time (finger fully lifted) required between two distinct
/// touch interactions. A tap that begins sooner than this after the previous
/// touch lifted is ignored entirely, so dismissing a popup cannot immediately
/// trigger whatever sits underneath it. Makes tapping feel intentional.
const TOUCH_DEBOUNCE_MS: u64 = 250;
/// Longest a touch poll may take before it is given up, so a transaction
/// that never finishes does not hold the shared I2C bus for ever. Well above
/// a page draw plus a card write, which keep the poll from running at all.
const TOUCH_POLL_TIMEOUT_MS: u64 = 3_000;

/// How long a panic stays on the log before the device reboots.
const PANIC_REBOOT_DELAY_MS: u32 = 3_000;

/// Idle period of the main task once everything is spawned.
const MAIN_LOOP_IDLE_SECS: u64 = 10;

/// Bring-up aid: play the happy chime once after boot so the speaker wiring
/// can be checked by ear. Turn off once the voice is confirmed on hardware;
/// the product is silent unless something matters.
const PLAY_BOOT_CHIME: bool = true;

/// Bring-up aid: a page to open once boot has finished, in place of the home
/// page or the Wi-Fi error. `Some(PageId::TestPattern)` or
/// `Some(PageId::Diagnostics)` reaches those pages on a board whose touch
/// does not work yet or that has neither Wi-Fi nor a clock.
const BOOT_PAGE: Option<PageId> = None;

static NET_RESOURCES: StaticCell<StackResources<NET_SOCKET_COUNT>> = StaticCell::new();
static WIFI_CONTROLLER: StaticCell<WifiController<'static>> = StaticCell::new();

/// Set once a panic is being handled, so a panic inside the handler resets
/// at once instead of recursing.
static PANICKING: AtomicBool = AtomicBool::new(false);

/// Report a panic, keep its message for the next boot, and reboot.
///
/// Runs with interrupts off: after a panic no task may carry on with state
/// that can no longer be trusted. The delay leaves the log line time to reach
/// the host before the reset tears the debug link down.
#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    critical_section::with(|_| report_panic_and_reset(info))
}

fn report_panic_and_reset(info: &PanicInfo) -> ! {
    if PANICKING.swap(true, Ordering::SeqCst) {
        software_reset();
    }

    // Formatting into `PanicText` cannot fail; it keeps what fits.
    let mut text = PanicText::new();
    if let Some(location) = info.location() {
        let _ = write!(text, "{}:{}: ", location.file(), location.line());
    }
    let _ = write!(text, "{}", info.message());
    crash::store_panic(&text);

    error!("PANIC at {}", text.as_str());
    error!("Rebooting in {} ms", PANIC_REBOOT_DELAY_MS);
    DelayImpl::new().delay_millis(PANIC_REBOOT_DELAY_MS);
    software_reset()
}

/// Log why the chip reset and, after a panic, what the panic said, and
/// publish both with the firmware version.
fn report_boot_cause() {
    let (reset_cause, last_panic) = log_reset_reason();
    DEVICE_STATUS.update(|status| {
        status.firmware_version = Some(FIRMWARE_VERSION);
        status.reset_cause = reset_cause;
        status.last_panic = last_panic;
    });
}

fn log_reset_reason() -> (Option<ResetCause>, Option<PanicMessage>) {
    let last_panic = crash::take_panic();
    let reason = reset_reason();
    let cause = crash::reset_cause(reason, last_panic.is_some());
    match (cause, reason) {
        (Some(cause), Some(reason)) => info!("Reset reason: {} ({:?})", cause.label(), reason),
        _ => warn!("Reset reason: unknown"),
    }
    if let Some(message) = &last_panic {
        warn!("Last panic: {}", message);
    }
    (cause, last_panic)
}

esp_bootloader_esp_idf::esp_app_desc!();

/// Spawn an embassy task, logging instead of panicking when its pool is full.
macro_rules! spawn_task {
    ($spawner:expr, $name:literal, $task:expr) => {
        match $task {
            Ok(token) => $spawner.spawn(token),
            Err(e) => error!("Failed to spawn {} task: {:?}", $name, e),
        }
    };
}

/// Build the station configuration from the compiled-in credentials.
fn station_config() -> Option<WifiConfig> {
    let ssid = Ssid::try_from(wifi_secrets::WIFI_SSID).ok()?;
    let authentication = if wifi_secrets::WIFI_PASSWORD.is_empty() {
        AuthenticationMethodConfig::Open
    } else {
        AuthenticationMethodConfig::Wpa2Personal(
            Password::try_from(wifi_secrets::WIFI_PASSWORD).ok()?,
        )
    };
    Some(WifiConfig::Station(
        StationConfig::default()
            .with_ssid(ssid)
            .with_authentication(authentication),
    ))
}

/// Bring the radio up and join the configured network.
///
/// Returns the station interface when the connection succeeded. Every failure
/// is logged and reported as `None`: the device then runs offline from the RTC.
#[allow(clippy::large_stack_frames)]
async fn setup_wifi(wifi_peripheral: esp_hal::peripherals::WIFI<'static>) -> Option<Interface> {
    if wifi_secrets::WIFI_SSID.is_empty() {
        info!("No WiFi network configured at build time; running offline");
        return None;
    }

    info!("Configuring radio...");
    let controller = match WifiController::new(wifi_peripheral, Default::default()) {
        Ok(controller) => WIFI_CONTROLLER.init(controller),
        Err(e) => {
            error!("WiFi init failed: {:?}", e);
            return None;
        }
    };
    let Some(interface) = Interface::try_station() else {
        error!("WiFi station interface already in use");
        return None;
    };
    info!("Radio ready");

    let Some(config) = station_config() else {
        error!("WiFi SSID or password is not valid for a station configuration");
        return None;
    };

    info!("Connecting to WiFi SSID: {}", wifi_secrets::WIFI_SSID);
    if let Err(e) = controller.set_config(&config) {
        error!("WiFi configuration failed: {:?}", e);
        return None;
    }
    match controller.connect_async().await {
        Ok(_) => {
            info!("WiFi connected");
            Some(interface)
        }
        Err(e) => {
            error!("WiFi connection failed: {:?}", e);
            None
        }
    }
}

/// Setup network stack and wait for configuration
///
/// Initializes the embassy-net stack with DHCP, spawns the network runner
/// task, then waits for link up and DHCP configuration.
async fn setup_network_stack(
    interface: Interface,
    spawner: &Spawner,
) -> &'static embassy_net::Stack<'static> {
    let resources = NET_RESOURCES.init(StackResources::new());
    let net_config = EmbassyNetConfig::dhcpv4(Default::default());
    // Local ports and sequence numbers must not be predictable.
    let rng = Rng::new();
    let seed = u64::from(rng.random()) << u32::BITS | u64::from(rng.random());
    let (stack, runner) = embassy_net::new(interface, net_config, resources, seed);

    static STACK: StaticCell<embassy_net::Stack<'static>> = StaticCell::new();
    let stack_ref = STACK.init(stack);
    spawn_task!(spawner, "wifi link status", wifi_link_task(stack_ref));

    spawn_task!(spawner, "WiFi runner", task_wifi_runner(runner));

    while !stack_ref.is_link_up() {
        info!("Waiting for network link...");
        Timer::after(Duration::from_millis(LINK_POLL_INTERVAL_MS)).await;
    }

    info!("Network link is up!");
    info!("Waiting for network configuration (DHCP)...");
    stack_ref.wait_config_up().await;

    // Give the network stack a moment to stabilize
    Timer::after(Duration::from_millis(NETWORK_SETTLE_MS)).await;
    info!("Network fully configured and ready");

    stack_ref
}

/// Perform time synchronization via NTP
#[allow(clippy::large_stack_frames)]
async fn sync_time(stack: &embassy_net::Stack<'static>) -> Option<u32> {
    info!("Performing time sync...");
    match udp_time_sync(stack).await {
        Ok(timestamp) => {
            info!("Time sync successful: {}", timestamp);
            Some(timestamp)
        }
        Err(e) => {
            error!("Time sync failed: {:?}", e);
            None
        }
    }
}

/// Create the application state around the SD card.
///
/// Runs before any time source is known, so the display has a state to
/// reference straight away. Storage is initialized later, once time resolves.
/// Build the shared application state.
///
/// Without a card there is no storage manager, so nothing ever waits on the
/// SD bus; sensors are still read and shown.
fn setup_app_state(
    sd_card: Option<embedded_sdmmc::SdCard<SdCardSpi, DelayImpl>>,
) -> &'static ConcreteGlobalStateType {
    static APP_STATE: StaticCell<ConcreteGlobalStateType> = StaticCell::new();
    let mut app_state = AppState::new();
    app_state.wifi_connected = false;
    app_state.time_known = false;
    app_state.run_state = AppRunState::Error;
    app_state.init_accumulator();
    if let Some(sd_card) = sd_card {
        let sd_card_manager = SdCardManager::new(sd_card, SimpleTimeSource::new(0));
        app_state.set_storage_manager(StorageManager::new(sd_card_manager));
        app_state.load_device_config();
    }

    APP_STATE.init(AsyncMutex::new(app_state))
}

/// Work out the current Unix time.
///
///   * WiFi up  -> NTP-sync, and persist the result to the DS3231 RTC.
///   * No WiFi  -> fall back to the time the RTC kept across power cycles.
///
/// The RTC sits on the shared I2C bus next to the sensors.
#[allow(clippy::large_stack_frames)]
async fn resolve_time(
    i2c_bus: &'static I2cBus,
    interface: Option<Interface>,
    spawner: &Spawner,
) -> Option<(u32, TimeSource)> {
    let mut time: Option<(u32, TimeSource)> = None;

    #[cfg(feature = "rtc-ds3231")]
    let mut rtc = {
        use baro_core::async_i2c_bus::AsyncI2cDevice;
        use baro_core::sensors::Ds3231Rtc;
        match Ds3231Rtc::new(AsyncI2cDevice::new(i2c_bus)).await {
            Ok(rtc) => Some(rtc),
            Err(e) => {
                error!("DS3231 RTC init failed: {:?}", e);
                None
            }
        }
    };
    #[cfg(not(feature = "rtc-ds3231"))]
    let _ = i2c_bus;

    // Whatever the RTC kept across the last power cycle is our default time.
    #[cfg(feature = "rtc-ds3231")]
    if let Some(rtc) = rtc.as_mut() {
        match rtc.read_unix().await {
            Ok(Some(t)) => {
                info!("RTC holds a valid time: {}", t);
                time = Some((t, TimeSource::Rtc));
            }
            Ok(None) => info!("RTC has no valid time yet (never synced)"),
            Err(e) => error!("Failed to read RTC: {:?}", e),
        }
    }

    // When WiFi is up, NTP is authoritative: sync and write it back to the RTC.
    if let Some(interface) = interface {
        let stack_ref = setup_network_stack(interface, spawner).await;
        if let Some(ntp_time) = sync_time(stack_ref).await {
            time = Some((ntp_time, TimeSource::Ntp));
            #[cfg(feature = "rtc-ds3231")]
            if let Some(rtc) = rtc.as_mut() {
                match rtc.set_unix(ntp_time).await {
                    Ok(()) => info!("RTC updated from NTP: {}", ntp_time),
                    Err(e) => error!("Failed to set RTC from NTP: {:?}", e),
                }
            }
        }
    }

    time
}

/// The network stack, once there is a Wi-Fi interface.
type NetStack = &'static embassy_net::Stack<'static>;

/// Microseconds since boot; the clock frames are timed with.
fn uptime_micros() -> u64 {
    Instant::now().as_micros()
}

/// Seconds since boot.
fn uptime_secs() -> u64 {
    Instant::now().as_secs()
}

/// State of the Wi-Fi link as the network stack sees it.
fn wifi_link(stack: Option<NetStack>) -> WifiLink {
    if wifi_secrets::WIFI_SSID.is_empty() {
        return WifiLink::NotConfigured;
    }
    match stack {
        Some(stack) if stack.is_link_up() => WifiLink::Connected {
            ipv4: stack
                .config_v4()
                .map(|config| config.address.address().octets()),
        },
        _ => WifiLink::Offline,
    }
}

/// Heap occupancy, saturating at the largest value the status can hold.
fn heap_usage() -> HeapUsage {
    let bytes = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    HeapUsage {
        used_bytes: bytes(esp_alloc::HEAP.used()),
        free_bytes: bytes(esp_alloc::HEAP.free()),
        internal_free_bytes: bytes(
            esp_alloc::HEAP.free_caps(esp_alloc::MemoryCapability::Internal.into()),
        ),
    }
}

/// Say so in the log when free internal RAM is under its minimum.
fn warn_when_internal_ram_is_low() {
    let free_bytes = heap_usage().internal_free_bytes;
    if free_bytes < INTERNAL_FREE_MINIMUM_BYTES {
        warn!(
            "Internal RAM low: {} bytes free, minimum {}",
            free_bytes, INTERNAL_FREE_MINIMUM_BYTES
        );
    }
}

/// Publish the facts that change on their own: uptime and heap.
fn refresh_device_status() {
    let heap = heap_usage();
    let uptime = uptime_secs();
    DEVICE_STATUS.update(|status| {
        status.uptime_secs = Some(uptime);
        status.heap = Some(heap);
    });
}

#[allow(clippy::large_stack_frames)]
#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    // === Core System Init ===
    rtt_target::rtt_init_log!(log::LevelFilter::Debug);
    info!("Logger initialized");
    info!("baro-firmware {}", FIRMWARE_VERSION);

    let hal_config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(hal_config);
    report_boot_cause();

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: RECLAIMED_HEAP_BYTES);
    esp_alloc::heap_allocator!(size: INTERNAL_HEAP_BYTES);
    esp_alloc::psram_allocator!(peripherals.PSRAM, esp_hal::psram);
    info!(
        "Heap ready: {} bytes used / {} bytes free",
        esp_alloc::HEAP.used(),
        esp_alloc::HEAP.free()
    );

    let timer_group = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timer_group.timer0, peripherals.FROM_CPU_INTR0);
    info!("Core system initialized");

    // === Concurrent Initialization: WiFi + Board ===
    // Run WiFi setup and board bring-up in parallel to speed up boot.
    info!("Starting concurrent WiFi and board initialization...");
    let resources = board_resources!(peripherals);
    let (interface, board_result) =
        embassy_futures::join::join(setup_wifi(peripherals.WIFI), board::init(resources)).await;

    let board = match board_result {
        Ok(board) => board,
        Err(e) => {
            // Nothing can be shown without the buses or the display.
            error!("Board bring-up failed: {}", e);
            loop {
                Timer::after(Duration::from_secs(MAIN_LOOP_IDLE_SECS)).await;
            }
        }
    };
    info!("=== Concurrent initialization complete ===\n");

    // Before any task shares the bus, so the log shows the wiring as it is.
    let i2c_devices = i2c_scan::log_bus_scan(board.i2c_bus).await;

    let wifi_connected = interface.is_some();
    let sd_card_present = board.sd_card_size_bytes > 0;
    let sd_card = if sd_card_present {
        SdCardState::Ready {
            size_bytes: board.sd_card_size_bytes,
        }
    } else {
        SdCardState::Missing
    };
    DEVICE_STATUS.update(|status| {
        status.i2c_devices = i2c_devices;
        status.sd_card = Some(sd_card);
    });
    DEVICE_STATUS.update(|status| status.wifi = Some(wifi_link(None)));
    spawn_task!(spawner, "status", status_task());

    // === Application State Setup (does NOT require WiFi) ===
    // WiFi status and time are filled in once connectivity is resolved.
    let app_state_ref = setup_app_state(sd_card_present.then_some(board.sd_card));

    // === Spawn Display + Touch IMMEDIATELY ===
    // The display starts on WifiStatus(Connecting) so the user sees
    // feedback right away, regardless of WiFi outcome.
    spawn_task!(spawner, "touch polling", touch_polling_task(board.touch));

    let mut display_manager = DisplayManager::new(board.display, DISPLAY_PROFILE, uptime_micros);
    display_manager.apply_config(app_state_ref.lock().await.device_config);
    frame_dump::publish(display_manager.frame_location());
    spawn_task!(
        spawner,
        "display manager",
        display_manager_task(display_manager, app_state_ref)
    );
    info!("Display now showing WiFi connecting page");
    #[cfg(feature = "debug-mailbox")]
    spawn_task!(spawner, "debug mailbox", debug_mailbox_task(app_state_ref));

    if let Some(gauge) = board.battery {
        spawn_task!(spawner, "battery", battery_task(gauge));
    }

    if let Some(imu) = board.imu {
        spawn_task!(spawner, "motion", motion_task(imu));
    }

    match board.speaker {
        Some(speaker) => {
            spawn_task!(spawner, "audio", audio_task(speaker));
            if PLAY_BOOT_CHIME {
                request_sound(Sound::HappyChime);
            }
        }
        None => info!("No speaker on this board; sound requests are ignored"),
    }

    // === Resolve a usable time source ===
    let display_sender = get_display_sender();
    let resolved = resolve_time(board.i2c_bus, interface, &spawner).await;
    let time = resolved.map(|(unix_secs, _)| unix_secs);
    let time_fix = resolved.map(|(unix_secs, source)| TimeFix {
        source,
        unix_secs,
        uptime_secs: uptime_secs(),
    });
    DEVICE_STATUS.update(|status| status.time = time_fix);

    // Readings are always taken and shown. Without a time they are counted
    // from boot and not stored: a reading written under a made-up time could
    // never be placed.
    let time_known = time.is_some();
    {
        let mut state = app_state_ref.lock().await;
        state.wifi_connected = wifi_connected;
        state.time_known = time_known;
        state.run_state = AppRunState::WifiConnected;

        if let Some(t) = time
            && let Some(storage) = state.storage_manager_mut()
        {
            match storage.init(t).await {
                Ok(_) => info!("Storage initialized with time: {}", t),
                Err(e) => {
                    error!("Storage init failed: {:?}", e);
                    if sd_card_present {
                        DEVICE_STATUS.update(|status| {
                            status.sd_card = Some(SdCardState::StorageFailed);
                        });
                    }
                }
            }
        }
    }

    if !sd_card_present {
        warn!("SD card unavailable -- readings are shown but not stored");
    } else if !time_known {
        warn!("No Wi-Fi time and no valid RTC time -- readings are shown but not stored");
        DEVICE_STATUS.update(|status| status.sd_card = Some(SdCardState::NoClock));
    }

    display_sender
        .send(DisplayRequest::NavigateToPage(
            BOOT_PAGE.unwrap_or(PageId::Home),
        ))
        .await;

    info!("Starting sensor and storage tasks...");
    let sensors = SensorsState::new(board.i2c_bus);
    spawn_task!(
        spawner,
        "sensor reading",
        background_sensor_reading_task(sensors, app_state_ref, time.unwrap_or(BOOT_TIME_SECS))
    );
    spawn_task!(
        spawner,
        "storage event processing",
        storage_event_processing_task(app_state_ref, time_known)
    );
    info!("Sensor and storage tasks started");

    info!("All tasks spawned\n");

    // === Main Loop ===
    loop {
        Timer::after(Duration::from_secs(MAIN_LOOP_IDLE_SECS)).await;
    }
}

#[embassy_executor::task]
async fn task_wifi_runner(mut runner: Runner<'static, Interface>) {
    info!("WiFi runner task started");
    runner.run().await
}

/// Background task for reading sensors and publishing rollup events
///
/// Reads all sensors on a fixed period, stamps the sample and hands it to the
/// accumulator via the app state.
#[allow(clippy::large_stack_frames)]
#[embassy_executor::task]
async fn background_sensor_reading_task(
    mut sensors: SensorsState,
    app_state: &'static ConcreteGlobalStateType,
    initial_unix_time: u32,
) {
    info!(
        "Sensor reading task started with initial time: {}",
        initial_unix_time
    );

    let started = Instant::now();
    let interval = Duration::from_secs(u64::from(SENSOR_READ_INTERVAL_SECS));
    let mut next_start = started + interval;

    loop {
        let values = sensors.read_all().await;
        // From the clock, not a count of cycles: a cycle lasts as long as
        // the slowest sensor takes, which can be more than the interval.
        let elapsed_secs = u32::try_from(started.elapsed().as_secs()).unwrap_or(u32::MAX);
        let timestamp = initial_unix_time.wrapping_add(elapsed_secs);
        debug!(
            "Sensor readings at {} (unix time): {:?}",
            timestamp,
            &values[..MAX_SENSORS]
        );
        let sensors = answering_sensors(&RawSample::new(timestamp, &values));
        DEVICE_STATUS.update(|status| status.sensors = Some(sensors));

        {
            let mut state = app_state.lock().await;
            if let Some(accumulator) = state.accumulator_mut() {
                accumulator.add_sample(timestamp, &values).await;
            }
        }

        // A cycle that overran starts the next one at once and owes nothing:
        // missed starts are dropped, never made up by reading back to back.
        Timer::at(next_start).await;
        next_start = (next_start + interval).max(Instant::now());
    }
}

/// How many of the sensors delivered a reading in `sample`.
fn answering_sensors(sample: &RawSample) -> SensorCount {
    let answering = SensorType::ALL
        .iter()
        .filter(|sensor| sample.value(sensor.index()).is_some())
        .count();
    SensorCount {
        answering: u8::try_from(answering).unwrap_or(u8::MAX),
        total: u8::try_from(SensorType::ALL.len()).unwrap_or(u8::MAX),
    }
}

/// Keep the device status current and tell the display when it changed.
#[embassy_executor::task]
async fn status_task() {
    let display_sender = get_display_sender();
    let mut next_heartbeat_secs = 0;
    loop {
        refresh_device_status();
        let _ = display_sender.try_send(DisplayRequest::RefreshStatus);
        if uptime_secs() >= next_heartbeat_secs {
            info!("Heartbeat: {}", Heartbeat(&DEVICE_STATUS.snapshot()));
            warn_when_internal_ram_is_low();
            next_heartbeat_secs = uptime_secs() + HEARTBEAT_INTERVAL_SECS;
        }
        Timer::after(Duration::from_secs(STATUS_REFRESH_INTERVAL_SECS)).await;
    }
}

/// Keep the Wi-Fi link state current from the moment the network stack
/// exists, so a join or DHCP that never finishes is visible.
#[embassy_executor::task]
async fn wifi_link_task(stack: NetStack) {
    loop {
        let wifi = wifi_link(Some(stack));
        DEVICE_STATUS.update(|status| status.wifi = Some(wifi));
        Timer::after(Duration::from_secs(STATUS_REFRESH_INTERVAL_SECS)).await;
    }
}

#[allow(clippy::large_stack_frames)]
#[embassy_executor::task]
async fn storage_event_processing_task(
    app_state: &'static ConcreteGlobalStateType,
    store_readings: bool,
) {
    info!("Storage event processing task started");

    let mut subscriber = match ROLLUP_CHANNEL.subscriber() {
        Ok(subscriber) => subscriber,
        Err(e) => {
            error!("No rollup subscriber slot left for storage: {:?}", e);
            return;
        }
    };
    let display_sender = get_display_sender();

    loop {
        let event = subscriber.next_message_pure().await;
        debug!("Storage task: Received rollup event");

        if store_readings {
            let mut state = app_state.lock().await;
            if let Some(storage) = state.storage_manager_mut()
                && let Err(e) = storage.process_event(event).await
            {
                error!("Storage write failed: {:?}", e);
            }
        }

        // Forward to display
        let _ = display_sender.try_send(DisplayRequest::UpdateData(Box::new(event)));
    }
}

/// Periodically measure the battery and tell the display.
#[embassy_executor::task]
async fn battery_task(mut gauge: BatteryGauge) {
    info!("Battery task started");
    let display_sender = get_display_sender();

    loop {
        let status = gauge.read().await;
        DEVICE_STATUS.update(|device| device.battery = status);
        let _ = display_sender.try_send(DisplayRequest::UpdateBattery(status));
        Timer::after(Duration::from_secs(BATTERY_POLL_INTERVAL_SECS)).await;
    }
}

/// Read the motion sensor, bounded by a timeout so that a device that stops
/// answering cannot stop the task. A failure is logged once, when it starts.
async fn read_motion(imu: &mut Imu, was_answering: bool) -> Option<MotionReading> {
    let timeout = Duration::from_millis(MOTION_READ_TIMEOUT_MS);
    match with_timeout(timeout, imu.read()).await {
        Ok(Ok(reading)) => {
            if !was_answering {
                info!("Motion sensor answers again");
            }
            Some(reading)
        }
        Ok(Err(e)) => {
            if was_answering {
                warn!("Motion sensor read failed: {:?}", e);
            }
            None
        }
        Err(_) => {
            if was_answering {
                warn!(
                    "Motion sensor gave no answer in {} ms",
                    MOTION_READ_TIMEOUT_MS
                );
            }
            None
        }
    }
}

/// Keep the device status's motion reading current, for the diagnostics
/// page. The readings are shown only: they are not stored.
///
/// The display is asked to refresh only while nothing else waits for it, so
/// a page that draws slower than the sensor is read shows the newest reading
/// each time it is free, and touches are never queued behind refreshes.
#[embassy_executor::task]
async fn motion_task(mut imu: Imu) {
    info!("Motion task started");
    let display_sender = get_display_sender();
    let mut answering = true;

    loop {
        let reading = read_motion(&mut imu, answering).await;
        answering = reading.is_some();
        DEVICE_STATUS.update(|status| status.motion = reading);
        if display_sender.is_empty() {
            let _ = display_sender.try_send(DisplayRequest::RefreshStatus);
        }
        Timer::after(Duration::from_millis(MOTION_READ_INTERVAL_MS)).await;
    }
}

/// Async task for polling touch input
///
/// Turns the controller's "finger is at (x, y)" reports into Press / Drag /
/// Release events: the first contact is a press, further contacts are drags,
/// and the lift releases at the last known position.
#[allow(clippy::large_stack_frames)]
#[embassy_executor::task]
async fn touch_polling_task(mut touch: Touch) {
    info!("Touch polling task started");
    let display_sender = get_display_sender();

    let mut was_touching = false;
    let mut last_point = TouchPoint { x: 0, y: 0 };
    // Timestamp of the last finger-lift, used to debounce rapid successive taps.
    let mut last_release: Option<Instant> = None;
    // True while the current touch interaction is being suppressed because it
    // began inside the debounce window of the previous lift.
    let mut ignoring_touch = false;

    loop {
        let Ok(polled) =
            with_timeout(Duration::from_millis(TOUCH_POLL_TIMEOUT_MS), touch.poll()).await
        else {
            error!(
                "Touch controller gave no answer in {} ms",
                TOUCH_POLL_TIMEOUT_MS
            );
            continue;
        };
        match polled {
            Ok(Some(point)) => {
                let first_contact = !was_touching;
                if first_contact {
                    ignoring_touch = last_release
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(TOUCH_DEBOUNCE_MS));
                    if ignoring_touch {
                        debug!("Touch task: Ignoring tap (debounce)");
                    }
                }
                was_touching = true;

                if !ignoring_touch {
                    last_point = point;
                    let event = if first_contact {
                        TouchEvent::Press(point)
                    } else {
                        TouchEvent::Drag(point)
                    };
                    let _ = display_sender.try_send(DisplayRequest::HandleTouch(event));
                }
            }
            Ok(None) if was_touching => {
                // Finger lifted: record the time for debounce and, unless this
                // interaction was ignored, send Release at the last position.
                was_touching = false;
                last_release = Some(Instant::now());
                if !ignoring_touch {
                    let _ = display_sender
                        .try_send(DisplayRequest::HandleTouch(TouchEvent::Release(last_point)));
                }
                ignoring_touch = false;
            }
            Ok(None) => {}
            Err(e) => error!("Touch scan error: {:?}", e),
        }

        Timer::after(Duration::from_millis(TOUCH_POLL_INTERVAL_MS)).await;
    }
}

/// Plays requested sounds; owns the speaker.
#[embassy_executor::task]
async fn audio_task(speaker: Max98357a) {
    voice::run(speaker).await
}

/// Carries out the commands a host writes through the debug probe.
#[cfg(feature = "debug-mailbox")]
#[embassy_executor::task]
async fn debug_mailbox_task(app_state: &'static ConcreteGlobalStateType) {
    debug_mailbox::run(DISPLAY_PROFILE, app_state).await
}

/// Display manager task for rendering pages
#[embassy_executor::task]
async fn display_manager_task(
    mut display_manager: DisplayManager<board::Display>,
    app_state: &'static ConcreteGlobalStateType,
) {
    let receiver = get_display_receiver();
    display_manager.run(receiver, app_state).await;
}
