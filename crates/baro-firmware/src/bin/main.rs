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
    DEVICE_STATUS, EARLIEST_PLAUSIBLE_UNIX_SECS, HeapUsage, Heartbeat, MotionReading, PanicMessage,
    PanicText, ResetCause, SdCardState, TimeSource, WifiLink,
};
use baro_core::display_manager::{
    DisplayManager, DisplayRequest, get_display_receiver, get_display_sender,
};
use baro_core::storage::accumulator::RollupEvent;
use baro_core::storage::{manager::StorageManager, sd_card::SdCardManager};
use baro_core::ui::core::PageId;
use baro_core::ui::{TouchEvent, TouchPoint};
use baro_firmware::app_state::{AppState, FirmwareState, ROLLUP_CHANNEL};
use baro_firmware::board::{self, BatteryGauge, DISPLAY_PROFILE, Imu, SdCardSpi, Touch};
use baro_firmware::board_resources;
use baro_firmware::bus_report::BusReporter;
use baro_firmware::crash;
#[cfg(feature = "render-profile")]
use baro_firmware::cycle_counter;
#[cfg(feature = "debug-mailbox")]
use baro_firmware::debug_mailbox;
use baro_firmware::drivers::max98357a::Max98357a;
use baro_firmware::frame_dump;
use baro_firmware::i2c_scan;
use baro_firmware::sensing;
use baro_firmware::time_source::SimpleTimeSource;
use baro_firmware::timekeeping::{RtcWriter, TimeKeeper};
use baro_firmware::touch::TouchInput;
use baro_firmware::voice;
use baro_firmware::wifi::Radio;
use embassy_executor::{SendSpawner, Spawner};
use embassy_net::{Config as EmbassyNetConfig, Runner, Stack, StackResources};
use embassy_sync::mutex::Mutex as AsyncMutex;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use esp_hal::interrupt::Priority;
use esp_hal::peripherals::{CPU_CTRL, FROM_CPU_INTR1, FROM_CPU_INTR2};
use esp_hal::rtc_cntl::SocResetReason;
use esp_hal::system::{Cpu, Stack as CoreStack, is_running, reset_reason, software_reset};
use esp_hal::{clock::CpuClock, rng::Rng, timer::timg::TimerGroup};
use esp_radio::wifi::{Interface, WifiController};
use esp_rtos::embassy::{Executor, InterruptExecutor};
use log::{debug, error, info, warn};
use static_cell::StaticCell;

/// Firmware version: the workspace version in the root `Cargo.toml`. The same
/// value is in the image's app descriptor (`esp_app_desc!`).
const FIRMWARE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Stack of the second core's main thread, which runs the display manager:
/// page drawing, the frame comparison and the panel driver.
const DISPLAY_CORE_STACK_BYTES: usize = 40 * 1024;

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

/// Internal RAM that should stay free: room for the radio and DMA buffers,
/// which cannot live in PSRAM. The heartbeat warns below it.
const INTERNAL_FREE_MINIMUM_BYTES: u32 = 24 * 1024;

/// Sockets available to the network stack.
const NET_SOCKET_COUNT: usize = 8;

/// Period of the battery measurement.
const BATTERY_POLL_INTERVAL_SECS: u64 = 30;

/// How often uptime and heap are refreshed for the diagnostics page.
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
/// that never finishes does not hold the shared I2C bus for ever.
const TOUCH_POLL_TIMEOUT_MS: u64 = 3_000;

/// Software interrupt the bus executor runs on. The scheduler takes the
/// first and the second core's start the second.
const BUS_EXECUTOR_INTERRUPT: u8 = 2;

/// Interrupt level of the bus executor: above every thread, so a task in
/// thread mode that blocks (a card write, a page draw on this core) cannot
/// hold its tasks up. Not above level 1, which the scheduler's own locks
/// mask, so its tasks can use timers safely.
const BUS_EXECUTOR_PRIORITY: Priority = Priority::Priority1;

/// How long a panic stays on the log before the device reboots.
const PANIC_REBOOT_DELAY_MS: u32 = 3_000;

/// Idle period of the main task once everything is spawned.
const MAIN_LOOP_IDLE_SECS: u64 = 10;

/// Bring-up aid: play the happy chime once after boot so the speaker wiring
/// can be checked by ear. Turn off once the voice is confirmed on hardware;
/// the product is silent unless something matters.
const PLAY_BOOT_CHIME: bool = true;

/// Bring-up aid: a page to open once boot has finished, in place of the home
/// page. `Some(PageId::TestPattern)` or `Some(PageId::Diagnostics)` reaches
/// those pages on a board whose touch does not work yet.
const BOOT_PAGE: Option<PageId> = None;

static NET_RESOURCES: StaticCell<StackResources<NET_SOCKET_COUNT>> = StaticCell::new();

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
    esp_hal::delay::Delay::new().delay_millis(PANIC_REBOOT_DELAY_MS);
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

/// Start the radio in station mode, on no network yet: the Wi-Fi task joins
/// one. `None` when the radio does not start; the device then runs offline.
fn start_radio(
    wifi_peripheral: esp_hal::peripherals::WIFI<'static>,
) -> Option<(WifiController<'static>, Interface)> {
    info!("Configuring radio...");
    let controller = match WifiController::new(wifi_peripheral, Default::default()) {
        Ok(controller) => controller,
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
    Some((controller, interface))
}

/// Build the network stack on the station interface and spawn its runner.
/// DHCP runs whenever the station is on a network.
fn start_network_stack(interface: Interface, spawner: &Spawner) -> Stack<'static> {
    let resources = NET_RESOURCES.init(StackResources::new());
    let net_config = EmbassyNetConfig::dhcpv4(Default::default());
    // Local ports and sequence numbers must not be predictable.
    let rng = Rng::new();
    let seed = u64::from(rng.random()) << u32::BITS | u64::from(rng.random());
    let (stack, runner) = embassy_net::new(interface, net_config, resources, seed);
    spawn_task!(spawner, "WiFi runner", task_wifi_runner(runner));
    stack
}

/// Build the shared application state.
///
/// Runs before any time source is known, so the display has a state to
/// reference straight away; storage starts once the time is known. Without a
/// card there is no storage manager, so nothing ever waits on the SD bus;
/// sensors are still read and shown.
fn setup_app_state(
    sd_card: Option<embedded_sdmmc::SdCard<SdCardSpi, esp_hal::delay::Delay>>,
) -> &'static FirmwareState {
    static APP_STATE: StaticCell<FirmwareState> = StaticCell::new();
    let mut app_state = AppState::new();
    app_state.init_accumulator();
    if let Some(sd_card) = sd_card {
        let sd_card_manager = SdCardManager::new(sd_card, SimpleTimeSource::new(0));
        app_state.set_storage_manager(StorageManager::new(sd_card_manager));
        app_state.load_device_config();
    }

    APP_STATE.init(AsyncMutex::new(app_state))
}

/// Microseconds since boot; the clock frames are timed with.
fn uptime_micros() -> u64 {
    Instant::now().as_micros()
}

/// Seconds since boot.
fn uptime_secs() -> u64 {
    Instant::now().as_secs()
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
    restart_if_second_core_is_left_running();
    #[cfg(feature = "render-profile")]
    cycle_counter::register();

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

    let radio = start_radio(peripherals.WIFI);
    let resources = board_resources!(peripherals);
    let board = match board::init(resources).await {
        Ok(board) => board,
        Err(e) => {
            // Nothing can be shown without the buses or the display.
            error!("Board bring-up failed: {}", e);
            loop {
                Timer::after(Duration::from_secs(MAIN_LOOP_IDLE_SECS)).await;
            }
        }
    };
    info!("=== Board initialized ===\n");

    // Before any task shares the bus, so the log shows the wiring as it is.
    let i2c_devices = i2c_scan::log_bus_scan(board.i2c_bus).await;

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
    DEVICE_STATUS.update(|status| status.wifi = Some(WifiLink::NotConfigured));
    spawn_task!(spawner, "status", status_task());

    // === Application State Setup ===
    // Storage starts once the time is known, at once from the RTC or later
    // from NTP.
    let app_state_ref = setup_app_state(sd_card_present.then_some(board.sd_card));

    // The DS3231 is read from thread mode, before anything else uses the bus
    // or draws on this core: a frame drawn while the read held the bus would
    // keep the bus tasks off it.
    let time_keeper = TimeKeeper::new(app_state_ref, board.i2c_bus, board.sd_card_size_bytes);
    let rtc_time = time_keeper.read_rtc().await;

    // === Touch, motion and sensors ===
    let bus_tasks = BusTasks {
        bus: board.i2c_bus,
        touch: board.touch,
        imu: board.imu,
    };
    // The bus tasks start at once, in the interrupt; the sampling task is
    // started further down and keeps in step with them from this.
    let readers_started = Instant::now();
    start_bus_executor(peripherals.FROM_CPU_INTR2, bus_tasks);

    // === Display ===
    // The display starts on the home page and never waits for the network.

    let mut display_manager = DisplayManager::new(board.display, DISPLAY_PROFILE, uptime_micros);
    display_manager.apply_config(app_state_ref.lock().await.device_config);
    frame_dump::publish(display_manager.frame_location());
    if is_running(Cpu::AppCpu) {
        warn!("Second core cannot be started; the display shares the first core");
        spawn_task!(
            spawner,
            "display manager",
            display_manager_task(display_manager, app_state_ref)
        );
    } else {
        start_display_core(
            peripherals.CPU_CTRL,
            peripherals.FROM_CPU_INTR1,
            display_manager,
            app_state_ref,
        );
    }
    info!("Display now showing the home page");
    #[cfg(feature = "debug-mailbox")]
    spawn_task!(spawner, "debug mailbox", debug_mailbox_task(app_state_ref));

    if let Some(gauge) = board.battery {
        spawn_task!(spawner, "battery", battery_task(gauge));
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

    // === Time and network ===
    match rtc_time {
        Some(unix_secs) => time_keeper.adopt(unix_secs, TimeSource::Rtc).await,
        None if sd_card_present => {
            // Readings are always taken and shown. Without a time they are
            // counted from boot and not stored: a reading written under a
            // made-up time could never be placed.
            warn!("No valid RTC time -- readings are shown but not stored until NTP answers");
            DEVICE_STATUS.update(|status| status.sd_card = Some(SdCardState::NoClock));
        }
        None => {}
    }
    if !sd_card_present {
        warn!("SD card unavailable -- readings are shown but not stored");
    }
    spawn_task!(spawner, "time keeping", time_task(time_keeper));

    match radio {
        Some((controller, interface)) => {
            let stack = start_network_stack(interface, &spawner);
            let radio = Radio::new(controller, stack, app_state_ref);
            spawn_task!(spawner, "WiFi", wifi_task(radio));
        }
        None => warn!("No radio -- running offline"),
    }

    if let Some(page) = BOOT_PAGE {
        get_display_sender()
            .send(DisplayRequest::NavigateToPage(page))
            .await;
    }

    info!("Starting sampling and storage tasks...");
    sensing::spawn_sampler(&spawner, app_state_ref, readers_started);
    spawn_task!(
        spawner,
        "storage event processing",
        storage_event_processing_task(app_state_ref)
    );
    info!("Sampling and storage tasks started");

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

/// Keep the device status current and tell the display when it changed.
#[embassy_executor::task]
async fn status_task() {
    let display_sender = get_display_sender();
    let mut next_heartbeat_secs = 0;
    let mut bus_reporter = BusReporter::new();
    loop {
        refresh_device_status();
        let _ = display_sender.try_send(DisplayRequest::RefreshStatus);
        if uptime_secs() >= next_heartbeat_secs {
            info!("Heartbeat: {}", Heartbeat(&DEVICE_STATUS.snapshot()));
            warn_when_internal_ram_is_low();
            bus_reporter.log().await;
            next_heartbeat_secs = uptime_secs() + HEARTBEAT_INTERVAL_SECS;
        }
        Timer::after(Duration::from_secs(STATUS_REFRESH_INTERVAL_SECS)).await;
    }
}

/// Owns the radio: joins the saved network and carries out the pages'
/// Wi-Fi requests.
#[allow(clippy::large_stack_frames)]
#[embassy_executor::task]
async fn wifi_task(radio: Radio) {
    radio.run().await
}

/// Takes up the time NTP gives after a join.
#[embassy_executor::task]
async fn time_task(time_keeper: TimeKeeper) {
    time_keeper.run().await
}

#[allow(clippy::large_stack_frames)]
#[embassy_executor::task]
async fn storage_event_processing_task(app_state: &'static FirmwareState) {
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

        {
            let mut state = app_state.lock().await;
            let started = Instant::now();
            if state.time_known
                && is_dated(&event)
                && let Some(storage) = state.storage_manager_mut()
            {
                let stored = storage.process_event(event).await;
                let took_ms = started.elapsed().as_millis();
                match (stored, rollup_kind(&event)) {
                    (Ok(()), Some(kind)) => info!("Stored {} rollup in {} ms", kind, took_ms),
                    (Ok(()), None) => {}
                    (Err(e), _) => error!("Storage write failed after {} ms: {:?}", took_ms, e),
                }
            }
        }

        // Forward to display
        let _ = display_sender.try_send(DisplayRequest::UpdateData(Box::new(event)));
    }
}

/// Which rollup `event` is, or `None` for a raw sample, which is kept in RAM
/// only.
fn rollup_kind(event: &RollupEvent) -> Option<&'static str> {
    match event {
        RollupEvent::RawSample(_) => None,
        RollupEvent::Rollup5m(_) => Some("5-minute"),
        RollupEvent::Rollup1h(_) => Some("hourly"),
        RollupEvent::RollupDaily(_) => Some("daily"),
    }
}

/// Whether `event` carries a Unix time rather than seconds from boot. An
/// event made just before the clock was set is not stored.
fn is_dated(event: &RollupEvent) -> bool {
    let timestamp = match event {
        RollupEvent::RawSample(sample) => sample.timestamp,
        RollupEvent::Rollup5m(rollup)
        | RollupEvent::Rollup1h(rollup)
        | RollupEvent::RollupDaily(rollup) => rollup.start_ts,
    };
    timestamp >= EARLIEST_PLAUSIBLE_UNIX_SECS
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
/// and the lift releases at the last known position. A press or a release
/// waits for room in the display channel; a drag is dropped when it is full.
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
                    if first_contact {
                        // A key acts on its press: wait for room rather than
                        // lose one.
                        display_sender
                            .send(DisplayRequest::HandleTouch(TouchEvent::Press(point)))
                            .await;
                    } else {
                        let event = TouchEvent::Drag(point);
                        let _ = display_sender.try_send(DisplayRequest::HandleTouch(event));
                    }
                }
            }
            Ok(None) if was_touching => {
                // Finger lifted: record the time for debounce and, unless this
                // interaction was ignored, send Release at the last position.
                was_touching = false;
                last_release = Some(Instant::now());
                if !ignoring_touch {
                    display_sender
                        .send(DisplayRequest::HandleTouch(TouchEvent::Release(last_point)))
                        .await;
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
async fn debug_mailbox_task(app_state: &'static FirmwareState) {
    debug_mailbox::run(DISPLAY_PROFILE, app_state).await
}

/// A reset of the first core alone (a debug probe's, for one) leaves the
/// second core running the old firmware, and it cannot be started again in
/// that state. A software reset restarts the whole chip, which stops it. Not
/// tried twice in a row: after a software reset the boot goes on, and the
/// display runs on the first core if the second is still busy.
fn restart_if_second_core_is_left_running() {
    let after_software_reset = matches!(
        reset_reason(),
        Some(SocResetReason::CoreSw | SocResetReason::CpuSw)
    );
    if is_running(Cpu::AppCpu) && !after_software_reset {
        warn!("Second core still running after this reset; restarting the chip");
        software_reset();
    }
}

/// Start the executor for the tasks that use the shared I2C bus: the sensors,
/// touch and the motion sensor. It runs on this core in an interrupt, so it
/// takes over from any thread at once. A card write is blocking SPI and holds
/// the thread executor for up to half a second (a new FAT cluster); reads on
/// a fixed timeline must not wait that long, and neither may a task that
/// holds the bus mid-transfer, which would keep every sensor off it.
///
/// The DS3231 is read once at boot from thread mode, before anything else
/// uses the bus or draws on this core; the time keeper, which starts storage
/// and so reads the card, stays in thread mode and leaves writing the time
/// NTP gives to the bus executor's [`RtcWriter`].
///
/// Call it from the first core, where `tasks` were made: the executor's
/// interrupt is bound to the core this runs on, and the tasks may run on no
/// other. This is the one place they are handed over, so they cannot reach
/// another executor.
fn start_bus_executor(software_interrupt: FROM_CPU_INTR2<'static>, tasks: BusTasks) {
    static EXECUTOR: StaticCell<InterruptExecutor<BUS_EXECUTOR_INTERRUPT>> = StaticCell::new();
    let spawner: SendSpawner = EXECUTOR
        .init(InterruptExecutor::new(software_interrupt))
        .start(BUS_EXECUTOR_PRIORITY);
    spawn_task!(
        spawner,
        "bus task launcher",
        start_bus_tasks(MadeOnThisCore(tasks))
    );
}

/// What the bus executor's tasks are started with.
struct BusTasks {
    bus: &'static board::I2cBus,
    touch: Touch,
    imu: Option<Imu>,
}

/// Values made on the first core, to be handed to the bus executor. Only
/// [`start_bus_executor`] makes one.
struct MadeOnThisCore<T>(T);

// SAFETY: esp-hal's async drivers are not `Send` because their interrupt
// handlers are bound to the core that made them, and the bus is not `Sync`
// because its driver is not `Send`. These were made on the first core and
// go only to the bus executor, which `start_bus_executor` starts on the
// first core as well, so they never leave it. The bus executor interrupts
// the thread that made them, but does not run alongside it: the driver is
// reached only through the bus's lock, whose state a critical section
// guards, and thread mode uses the bus only before the executor starts
// (the bus scan and the DS3231 read at boot).
unsafe impl Send for MadeOnThisCore<BusTasks> {}

/// Start the touch, motion and sensor tasks on the executor this runs on.
#[embassy_executor::task]
async fn start_bus_tasks(tasks: MadeOnThisCore<BusTasks>) {
    // SAFETY: this runs as an Embassy task, polled with the context the
    // executor made; the only way to the `Spawner` of an interrupt executor.
    let spawner = unsafe { Spawner::for_current_executor() }.await;
    let BusTasks { bus, touch, imu } = tasks.0;
    spawn_task!(spawner, "touch polling", touch_polling_task(touch));
    if let Some(imu) = imu {
        spawn_task!(spawner, "motion", motion_task(imu));
    }
    spawn_task!(spawner, "RTC writer", rtc_writer_task(RtcWriter::new(bus)));
    sensing::spawn_readers(&spawner, bus);
}

/// Writes the time NTP gives to the DS3231.
#[embassy_executor::task]
async fn rtc_writer_task(rtc_writer: RtcWriter) {
    rtc_writer.run().await
}

/// Start the second core with an executor of its own that runs the display
/// manager and nothing else. Drawing and sending a frame takes tens of
/// milliseconds of CPU with no await in it; on its own core it holds up
/// neither touch polling, the sensors nor the radio's tasks, and they do not
/// hold up a frame.
fn start_display_core(
    cpu_control: CPU_CTRL<'static>,
    software_interrupt: FROM_CPU_INTR1<'static>,
    display_manager: DisplayManager<board::Display>,
    app_state: &'static FirmwareState,
) {
    static STACK: StaticCell<CoreStack<DISPLAY_CORE_STACK_BYTES>> = StaticCell::new();
    static EXECUTOR: StaticCell<Executor> = StaticCell::new();

    esp_rtos::start_second_core(
        cpu_control,
        software_interrupt,
        STACK.init(CoreStack::new()),
        move || {
            EXECUTOR.init(Executor::new()).run(|spawner| {
                spawn_task!(
                    spawner,
                    "display manager",
                    display_manager_task(display_manager, app_state)
                );
            });
        },
    );
}

/// Display manager task for rendering pages
#[embassy_executor::task]
async fn display_manager_task(
    mut display_manager: DisplayManager<board::Display>,
    app_state: &'static FirmwareState,
) {
    let receiver = get_display_receiver();
    display_manager.run(receiver, app_state).await;
}
