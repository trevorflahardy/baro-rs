# CLAUDE.md

Guidance for Claude Code working in this repository. Read [AGENTS.md](AGENTS.md) for the full project philosophy; this file captures the non-obvious, operational rules.

## Build & Development

Three-crate workspace: `baro-core` (platform-agnostic library), `baro-firmware` (ESP32-S3 binary), `baro-simulator` (desktop SDL2 simulator). The firmware is the workspace `default-members` target, but it requires `--target xtensa-esp32s3-none-elf -Z build-std=alloc,core` — so bare `cargo build` / `cargo check` will **not** work. Always go through the Makefile.

```bash
# Firmware (ESP32-S3)
make fw              # Debug build (with the debug mailbox)
make fw-release      # Release build (LTO "fat", opt-level "s", single codegen unit)
make fw-release-check  # fw-release, then fail if the image carries the mailbox, benchmark or profiler (CI runs this)
make fw-bench        # Release build + debug mailbox + render profiler, in target/xtensa-esp32s3-none-elf/fw-bench/
make fw-check        # Type-check (with the mailbox, without it, and with the profiler)
make fw-clippy       # Lint (-D warnings; same three builds)
make run / run-release  # cargo run on device
make attach          # Follow the log of the firmware already running (no flash, no reset)
make device-flash FW_PROFILE=fw-bench    # Flash an ELF already built (no build), reset, wait until it answers and has drawn a frame (no wait for release)
make device-shot     # Save the frame the running device shows to target/device-shots/device.png
make device-goto PAGE=diagnostics        # Show a page on the running device (home, settings, display, diagnostics,
                                         # pattern, wifi, dial-<sensor>, trend-<sensor>, e.g. dial-co2)
make device-tap X=233 Y=90               # Tap the running device's panel
make device-swipe X1=340 Y1=233 X2=120 Y2=233  # Swipe on it
make device-panic    # Make it panic and reboot, to check panic handling
make device-bench FRAMES=16              # Redraw the page on screen FRAMES times; time clear, draw, compare and a whole-frame send
make device-bench-pages PAGES="home dial-co2" FRAMES=12 LABEL=before  # goto + last-frame + bench per page; table + target/device-bench/<LABEL>.json
make device-bench-compare BEFORE=before AFTER=after                   # Two saved runs side by side: before -> after and the ratio per cell
make device-last-frame                   # Draw and flush time of the last frame it drew, and how much it sent
make device-ls       # List the files on its SD card
make device-pull FILE=roll_5m.bin        # Copy a file off its SD card into target/device-files/
make device-history  # Pull FILE (default roll_5m.bin) and print its last LAST (12) records as readings
                     # attach / device-* read FW_PROFILE=debug (default) | release | fw-bench: the build on the device
make fw BOARD=amoled-143  # BOARD picks the board feature; amoled-143 is the default and the only board

# Simulator (desktop, SDL2)
make sim             # PROFILE=round-240 (default) | round-466 | round-<N> | <W>x<H>
make sim-shots       # Render every page of PROFILE to target/sim-shots/*.png
make sim-shots-baseline  # Render round-466, 320x240 and round-466 --missing co2 into target/sim-shots-baseline/
make sim-shots-compare   # Render them again; fail listing every PNG that is not byte-identical to the baseline
make sim-check
make sim-clippy
make test            # Host unit tests: baro-core (with and without render-profile) + baro-simulator + scripts

# Cross-cutting
make check-all       # Type-check firmware + simulator
make clippy-all      # Lint everything
make fmt             # cargo fmt --all
make fmt-check       # cargo fmt --all -- --check

# Flash & monitor
espflash flash --monitor target/xtensa-esp32s3-none-elf/release/baro-firmware
```

**Toolchain:** `esp` channel pinned in `rust-toolchain.toml`. `build-std = ["alloc", "core"]` for firmware only. Rust edition 2024, MSRV 1.95. CI pins Xtensa Rust via `ESP_RUST_VERSION` in `.github/workflows/rust_ci.yml` and `firmware_release.yml` (bump both together); keep the local `esp` toolchain on the same version (`espup install --toolchain-version 1.98.1.0`). Stay below Xtensa Rust 1.99 while `xtensa-lx-rt` is 0.23 (esp-hal 1.2): from 1.99 on its reset routine is assembled out of order, the image builds, and the firmware dies before `main` (`probe-rs` reports `Breakpoint(Software)` in ROM at `0x400003c0`). `xtensa-lx-rt` 0.24 fixes it and needs esp-hal 1.3.

**Versions & releases:** the firmware/software version is `[workspace.package] version` in the root `Cargo.toml` (every crate inherits it); never bump it by hand, release-please does it in its release PR. Hardware revisions are `hw-<board>-<N>` tags. PR titles must be conventional commits, they drive the version and `CHANGELOG.md`. See [RELEASING.md](RELEASING.md).

**Wi-Fi network:** nothing is compiled in. The network is picked on the device (Settings, Wi-Fi) and saved in `config.bin` on the SD card; see Networking & time.

**Simulator prereq:** SDL2 (`brew install sdl2` on macOS). `.cargo/config.toml` points `aarch64-apple-darwin` rustflags at `/opt/homebrew/lib`.

## Code Quality Rules

These are mandatory — CI and review enforce them.

### Verification before returning a task
After any code change, run **`make fmt-check`** and **`make clippy-all`** (or at minimum `make sim-clippy` if the ESP toolchain isn't available locally). Fix every failure before reporting completion. Clippy warnings are treated as errors (`-D warnings`).

### Style
- **No magic numbers.** Constants must have descriptive names with units: `LOG_FLUSH_INTERVAL_SECS`, `DISPLAY_WIDTH_PX`, `DISPLAY_REFRESH_HZ`. No bare literals in logic.
- **No panics in production code.** Use `Result` / `Option`. All errors flow through the centralized `AppError` (core) and `SensorError` (sensor layer) types — expand these rather than introducing ad-hoc error types.
- **Imports at top of file.** Never inside functions unless there's a concrete reason (feature-gated cycle, etc.).
- **`rustfmt` is mandatory.** Do not fight it. Don't commit unformatted code.
- **Clarity over cleverness.** This firmware runs unattended for months/years. Prefer short functions, meaningful names, and obvious control flow over micro-optimizations.
- **Self-documenting code first.** Add doc comments only when behavior is non-obvious, hardware is subtle, or invariants must be preserved. Don't restate the code.
- **Small modules, single responsibility.** If a file is sprawling, split it. The `pages/`, `ui/`, `sensors/`, and `storage/` trees already follow this pattern.
- **Hardware access is centralized.** Shared buses (SPI, I²C) must be serialized and race-free by construction. Don't scatter raw GPIO/bus manipulation outside the `hal` / firmware layer.
- **Timestamps are UTC Unix epoch.** Convert to local time for display only.

## Workspace Structure

```
baro-rs/
├── crates/
│   ├── baro-core/        # #![no_std] + alloc, platform-agnostic
│   ├── baro-firmware/    # ESP32-S3 binary (Embassy, esp-hal)
│   └── baro-simulator/   # Desktop simulator (embedded-graphics-simulator + SDL2)
├── Makefile              # Canonical build commands
├── .cargo/config.toml    # Per-target rustflags (no global target)
├── rust-toolchain.toml   # esp channel
├── AGENTS.md             # Full project philosophy / coding creed
└── STORAGE.md            # On-SD persistence format details
```

### `baro-core` layout

```
crates/baro-core/src/
├── lib.rs                # #![no_std], pub modules below
├── app_state.rs          # Shared application state containers
├── async_i2c_bus.rs      # Shared async I2C bus handle
├── audio/                # Voice: Sound vocabulary, Synth (16-bit PCM), request_sound channel
├── config.rs             # Runtime configuration / settings persistence (device settings, saved Wi-Fi network)
├── diagnostics/          # DeviceStatus store, ResetCause, panic record, frame timing, motion reading, heartbeat line, debug mailbox commands, render benchmark and profile
├── display_manager.rs    # Frame-pacing + page-draw orchestration
├── display_profile.rs    # DisplayProfile: panel size, shape, content bounds, size class
├── framebuffer.rs        # PSRAM-backed frame buffer: drawn and shown frames, row-band flush, PanelRows
├── i2c_scan.rs           # Known I2C devices + boot-scan classification/formatting
├── metrics.rs            # Derived metrics & summary calculations
├── power.rs              # BatteryStatus (LiPo voltage -> percent)
├── sensor_store.rs       # Cross-task sensor value storage
├── widgets.rs            # Small reusable drawables (not full UI components)
├── wifi/                 # WifiCommand channel, WifiState store (link, scan, networks), NetworkName / Passphrase / Credentials
├── sensors/              # bh1750, bmp388, scd41, sht40 drivers + IndexedSensor
├── storage/              # accumulator, manager, rollup_storage, sd_card
├── pages/
│   ├── home/             # face.rs (FacePage), face_layout, complication, verdict, gauge, dial.rs (DialPage)
│   ├── factory.rs        # PageWrapper::create (the one place pages are built), back_target
│   ├── settings/         # list.rs (SettingsPage), display.rs (DisplaySettingsPage)
│   ├── wifi/             # panel.rs (WifiPage), password.rs (PasswordPage), icons (signal bars, lock)
│   ├── trend/            # page, plot, data, stats, constants
│   ├── diagnostics/      # page.rs (DiagnosticsPage), section, rows
│   ├── test_pattern.rs   # Display and touch test pattern
│   ├── page.rs           # Page trait + PageWrapper enum
│   ├── page_manager.rs   # Transitions
│   └── constants.rs
└── ui/
    ├── core.rs           # Action, PageEvent, PageId, SensorData, TouchEvent
    ├── gfx/              # Canvas, font atlases, AA shapes, charts, blending, trig
    ├── keyboard.rs       # On-screen keyboard: printable ASCII on four layers, KeyGrid (key size and hit math)
    ├── kit.rs            # Look (type scale + scaling), header, chip, chevrons
    ├── list.rs           # ScrollList: rows that scroll by drag and select by tap, row drawing, scroll indicator
    ├── reading.rs        # How a reading is written, including a missing one
    └── styling/          # colors, typography (TypeScale), layout, style, theme
```

### `baro-firmware` layout

```
crates/baro-firmware/src/
├── bin/main.rs           # Embassy entry point; spawns long-lived tasks
├── app_state/            # FirmwareState: the core app state with the board's types
├── sensing.rs            # One task per sensor on its own schedule; the sampling task
├── bus_report.rs         # Logs I2C bus time and each sensor's reads with the heartbeat
├── board/                # mod.rs (shared types), battery.rs, waveshare_amoled_143.rs
├── drivers/              # qspi_amoled/ (SH8601/CO5300, pixels streamed through two DMA buffers), ft3168.rs, qmi8658.rs, max98357a.rs
├── touch.rs              # TouchInput trait every board's touch chip implements
├── voice.rs              # Audio task body: plays requested sounds through the speaker
├── crash.rs              # Panic record kept in RTC memory across a reboot; reset cause
├── cycle_counter.rs      # CCOUNT as the render profiler's clock (`render-profile` feature)
├── clock.rs              # Unix time since the clock was set; moves forward only
├── timekeeping.rs        # TimeKeeper: DS3231 read at boot, sets the clock, starts storage on the first time; RtcWriter: NTP time to the DS3231
├── debug_mailbox.rs      # Commands a host writes through the probe (`debug-mailbox` feature), for `make device-goto` / `device-tap` / `device-swipe` / `device-ls` / `device-pull` / `device-bench` / `device-last-frame`
├── frame_dump.rs         # Where the shown frame is stored, for `make device-shot`
├── i2c_scan.rs           # Boot-time I2C bus scan (probing + logging)
├── ntp.rs                # NTP over UDP
├── time_source.rs        # Unix time -> FAT timestamps for embedded-sdmmc
├── wifi.rs               # Radio: the one task that owns the WifiController (join, scan, forget, rejoin)
└── lib.rs
```

## Architecture Overview

### Async task model
Embassy on the ESP32-S3 (dual-core Xtensa LX7). The first core has two executors: a thread-mode one for storage, sampling, networking, status, the time keeper and the debug mailbox (the display manager too when the second core cannot start), and the **bus executor** (`start_bus_executor`, an `InterruptExecutor` on `FROM_CPU_INTR2` at `Priority1`) for every task that uses the shared I2C bus: the sensor readers, touch polling, the motion sensor and `RtcWriter` (which writes the time NTP gives to the DS3231 and hands it to the thread-mode `TimeKeeper`). The DS3231 is read once at boot from thread mode, before the bus executor starts and before anything draws on the first core. It runs in an interrupt, so it takes over from thread mode at once: a card write is blocking SPI that holds the thread executor for 100 ms or more each time (up to half a second when a file takes a new FAT cluster), and a sensor read on a fixed timeline, or a task holding the bus mid-transfer, must not wait behind it. Keep anything that touches the SD card, takes the app-state lock or runs long off the bus executor, and keep its tasks short between awaits; it is not above `Priority1`, which esp-rtos's own locks mask. esp-hal's async drivers are not `Send`, so its tasks are started by one launcher (`start_bus_tasks`) that receives them in `MadeOnThisCore`. `start_display_core` starts the second core with an executor that runs the display manager alone. Drawing and sending a frame is tens of milliseconds of CPU with no await in it, so on the first core it would hold every thread-mode task up for that long. All cross-task communication is via `embassy-sync` primitives (`PubSubChannel`, `Signal`, `Mutex`) on `CriticalSectionRawMutex`, which is what lets a task on one core talk to one on the other; anything handed to the display manager must be `Send`. The second core's main thread has a stack of `DISPLAY_CORE_STACK_BYTES` (40 KB) in internal RAM; pages are built on it and the deepest use measured on the device is about 20 KB, so measure again before a page grows much (the stack is a static that starts zeroed, so its high-water mark can be read through the probe). A reset of the first core alone (a debug probe's `reset`) leaves the second core running, and it cannot be started again like that: `restart_if_second_core_is_left_running` restarts the whole chip once (the log reads `Reset reason: software`), and if the core is still busy after that the display manager runs on the first core's thread-mode executor with a warning.

### Data flow
```
Sensors (one task each) → LATEST_READINGS → sampling task, every 10 s → [i32; MAX_SENSORS]
        → Accumulator  → PubSub(RollupEvent) ─┬─→ Storage Manager (SD card)
                                              └─→ Display Manager (UI)
```

- **Sensors** are each read by a task of their own (`sensing.rs`), on a `SensorSchedule`: a named interval and timeout per sensor (`SHT40_SCHEDULE` 10 s, `SCD41_SCHEDULE` 30 s, `BH1750_SCHEDULE` 10 s, `BMP388_SCHEDULE` 30 s), chosen for what the reading is used for; changing one changes no other sensor's timing. Starts sit on a fixed timeline (`sensors::ReadSchedule`): a late read does not shift the ones after it, and starts passed while a read overran are dropped, not made up. No sensor waits for another: `AsyncI2cDevice` holds the bus for one transfer at a time, so a sensor waiting for its conversion (the SCD41's 5 s) leaves it free. The driver is built afresh for each read. A read that fails, or does not finish within its timeout and is given up, makes the sensor's slots missing at once and is logged when the failures start; each touch poll is bounded by `TOUCH_POLL_TIMEOUT_MS`. Readings go to `sensors::LATEST_READINGS` with the time they were read; the sampling task takes them every `SAMPLE_INTERVAL_SECS` (10 s, on its own fixed timeline: the accumulator counts 30 samples to a five-minute rollup), stamps the sample from the clock and hands it to the accumulator. A reading older than its sensor's `max_age()` (interval plus timeout) is missing in the sample.
- **Accumulator** (`storage/accumulator.rs`) buffers samples and emits rollups when tier thresholds are met.
- **Rollup tiers:** `RawSample`, `FiveMinute`, `Hourly`, `Daily`.
- **Time windows:** 1m, 5m, 30m, 1h, 12h, 1d, 1w (`TimeWindow::ALL`).
- **ROLLUP_CHANNEL** (`PubSubChannel`) fans events out to storage and UI subscribers.
- **Storage** appends 5-minute, hourly and daily rollups to files on the card and rewrites `lifetime.bin` with each 5-minute rollup. Raw samples are kept in RAM only (the last `RAW_SAMPLES_CAPACITY`, about an hour) and are gone after a reboot. See [STORAGE.md](STORAGE.md).
- **No SD card:** the firmware builds no storage manager; sensors are still read and shown, and nothing is persisted.
- **No time** (no NTP and no valid DS3231 time): sensors are still read and shown, with timestamps counted in seconds from boot (below `diagnostics::EARLIEST_PLAUSIBLE_UNIX_SECS`). No rollup is written to the card (`SdCardState::NoClock`), and the diagnostics page says `No clock`; `config.bin` is still written. When NTP later gives the time, `TimeKeeper` sets the clock, the accumulator drops its partial windows (`discard_partial_windows`), storage loads what the card holds and the card state becomes `Ready`.
- **Live readings** on pages come from raw samples only (`SensorData::from_raw_sample`); rollup events refresh trend data but never overwrite the live values.

### Missing readings
A sensor that is absent or fails a read is **missing**, never 0.

- `storage::MISSING_READING` (`i32::MIN`) marks a missing slot in `values[]`, raw samples and rollups. Every slot starts missing, a read that fails or is given up makes its sensor's slots missing again, and a reading too old for its sensor's schedule counts as missing in a sample; the driver is built afresh for every read, so a sensor that comes back shows values again without a reboot.
- Read slots through `RawSample::value` / `Rollup::{avg,min,max}_value` (`Option<i32>`); never compare raw `i32`s against the marker.
- The accumulator leaves missing readings out of avg/min/max; a window with no valid reading is itself missing, and a higher tier skips it.
- `SensorData` fields are `Option<f32>`. Pages format every reading through `ui::reading::write_reading`, which writes `MISSING_READING_TEXT` (`"--"`) for `None`. Keep value formatting there.
- Trend graphs draw a gap (`DataPoint::gap`) where a reading is missing; stats with no valid reading show `"--"`.

### Type-safe sensor indexing

Sensors use const generics to guarantee correct array indices at compile time. Read the comment block in `sensors/mod.rs` — **there is no runtime check** that a sensor's readings land at the right indices, only the type-level guarantee through `IndexedSensor<S, START, COUNT>`.

```rust
type SHT40Indexed<I>  = IndexedSensor<SHT40Sensor<I>,  0, 2>;  // temp+humidity @ [0..2]
type SCD41Indexed<I>  = IndexedSensor<SCD41Sensor<I>,  2, 1>;  // CO2           @ [2]
type BH1750Indexed<I> = IndexedSensor<BH1750Sensor<I>, 3, 1>;  // lux           @ [3]
type BMP388Indexed<I> = IndexedSensor<BMP388Sensor<I>, 4, 1>;  // pressure      @ [4]
```

| Constant      | Index | Sensor | I2C address | Unit     |
|---------------|-------|--------|-------------|----------|
| `TEMPERATURE` | 0     | SHT40  | 0x44        | °C       |
| `HUMIDITY`    | 1     | SHT40  | 0x44        | %        |
| `CO2`         | 2     | SCD41  | 0x62        | ppm      |
| `LUX`         | 3     | BH1750 | 0x23        | lux      |
| `PRESSURE`    | 4     | BMP388 | 0x76        | hPa      |
| —             | —     | DS3231 | 0x68        | time     |

Every I2C device has its own address and sits directly on one shared bus, together with each board's own touch controller (and, on the
Waveshare board, its QMI8658 IMU at 0x6B and PCF85063 RTC at 0x51).

Right after board bring-up, before any task uses the bus, the firmware scans it once (`baro-firmware/src/i2c_scan.rs`): a zero-length write to every address 0x08..=0x77, each probe bounded by a timeout, logging one line per responder (`0x44 SHT40` / `unknown device`), a summary, and a WARN per expected device that did not answer. Device names, addresses and classification live in `baro-core/src/i2c_scan.rs`; the firmware marks external sensors expected from its own cargo features (`KnownDevice::expected_if`), and the board's own parts come from its `I2C_DEVICES`.

The DS3231 is a real-time clock used as a **time source only** — it is not part
of the `values[]` array and has no index. It keeps Unix time across power cycles
so the device can run offline (no WiFi/NTP); see `bin/main.rs` for the time
resolution flow.

`SensorType` (in `sensors/mod.rs`) is the canonical enum used by UI surfaces. Its `ALL` slice drives anything that enumerates sensors (e.g. `DiagnosticsPage`) — extend `ALL` when adding a new sensor so those surfaces pick it up automatically.

Feature flags (all enabled by default):
`sensor-sht40`, `sensor-scd41`, `sensor-bh1750`, `sensor-bmp388`, `rtc-ds3231`. `debug-mailbox` and `render-profile` are off by default; see Diagnostics and Measuring rendering.

### UI framework

Custom UI kit in `ui/`, drawn onto an `embedded-graphics` target with its own anti-aliased text and shapes. **There is no fixed display size.** A `DisplayProfile` (`display_profile.rs`) describes the panel: size, shape (`Rectangular` / `Round`), `content_bounds()` (the inscribed square on round panels) and a `SizeClass`. Pages lay out relative to the profile; never write absolute screen coordinates or assume 320×240. On a round panel a page that wants the whole glass lays out against the circle (`center()`, `diameter_px()`, `is_visible()`), not the inscribed square. Verify UI changes on several profiles with `make sim-shots PROFILE=...`.

- **Core** (`ui/core.rs`) — `Action`, `PageEvent`, `PageId`, `SensorData`, `TouchEvent`.
- **Rendering** (`ui/gfx/`) — pages draw onto a `Canvas`: a `DrawTarget<Color = Rgb565>` that can also blend a colour into a pixel at a coverage. `FrameBuffer` implements it. Shapes (`fill_circle`, `stroke_arc`, `fill_rounded_rect`, `stroke_line`) are integer signed-distance functions in 1/16 px; `stroke_curve` / `fill_under_curve` draw a chart from one sub-pixel height per column. No drawing call allocates. New rendering math gets host tests.
- **Fonts** — Figtree Medium and Bold (SIL OFL 1.1, `crates/baro-core/assets/fonts/`, licence alongside). `crates/baro-core/build.rs` rasterises them with `fontdue` (a build dependency, never in the firmware) into 4-bit coverage atlases; the sizes are listed there. Add a size or a character in `build.rs`, not at run time. The large numeral atlases hold only digits and the characters readings use.
- **Look** (`ui/kit.rs`) — `Look::new(profile)` picks a `TypeScale` (`LARGE` from 400 px on the shortest side, else `SMALL`) and scales dimensions written for the 466 px reference panel: `look.px(116)`. Name every such dimension as a `*_REF_PX` constant. `DisplayProfile::safe_band(top, height, margin)` gives the widest rectangle inside the glass for a row. Shared pieces: `draw_header`, `draw_chip`, chevrons, `draw_more_dots`. `look.header_zone()` is the back target on pages with a header.
- **Styling** — palette (`colors.rs`: true-black background, one accent per quality level), `TypeScale` (`typography.rs`), `Style`. The quality ramp is cyan (Excellent), green (Good), amber (Poor), red (Bad); each level's background is its foreground at `STATUS_TINT_ALPHA` over black. Colour carries quality only. Numeral atlases have tabular digits, so a changing reading does not shift.
- **Redraw** — a page clears its area and redraws it whole. `FrameBuffer` keeps a copy of what the panel shows and `flush` compares the two row by row and sends only what differs, as bands of rows: each band is as wide as its rows' changed columns (2 px aligned), and bands merge when sending the pixels between them costs less than opening another window (`BAND_MERGE_COST_PX`), so pages do not track dirty sub-regions. `flush` returns the bounding box of everything it sent. The frame buffer remembers which rows were drawn on since the last clear: a clear to the same colour rewrites only those, and a flush compares only rows drawn on or cleared. The first flush sends the whole frame, because a panel powers up showing whatever its memory held. This costs a second frame of PSRAM (434 KB at 466×466). A panel takes pixels through `framebuffer::PanelRows` (`write_rows`: a window and its rows as `&[u16]` slices); `ByPixel` adapts any `DrawTarget` (the simulator). The AMOLED driver stages each chunk of a window in one DMA buffer while the other is on the wire.
- **Where a frame's time goes** — the frame buffers are in PSRAM behind a 64 KB data cache, so clearing, comparing and staging are bound by the PSRAM bus, and a whole frame takes 21.7 ms on the 40 MHz QSPI wire whatever the code does. `ESP_HAL_CONFIG_DATA_CACHE_LINE_SIZE = "64B"` (`.cargo/config.toml`) is there for those streams. Shapes are bound by the CPU: fill whole runs with `Canvas::fill_row` and work out only edge pixels one by one (`stroke_arc` finds the fully covered columns of each row; discs and rounded rectangles likewise), and take square roots in 32 bits (a 64-bit `isqrt` is about ten times slower on this CPU). Measure on the device before and after changing a rasteriser; see Measuring rendering.
- **Touch targets** — at least 9 mm, which is `TOUCH_TARGET_REF_PX` (116 px) on the 466 px panel.

### Pages

All pages implement the `Page` trait (`draw_page`, `handle_touch`, `on_event`, `update`, `is_dirty` / `mark_clean`). `PageWrapper` is the enum the manager dispatches over.

| Page                   | Module                       | Purpose                                           |
|------------------------|------------------------------|---------------------------------------------------|
| `FacePage`             | `pages/home/face.rs`         | Home: every reading as a round complication around a verdict |
| `DialPage`             | `pages/home/dial.rs`         | One sensor: big reading, gauge ring, quality chip |
| `TrendPage`            | `pages/trend/page.rs`        | One sensor over a time window, with avg/min/max   |
| `DiagnosticsPage`      | `pages/diagnostics/page.rs`  | Live readings and the device's own state, in sections |
| `TestPatternPage`      | `pages/test_pattern.rs`      | Display geometry, colour and touch check          |
| `SettingsPage`         | `pages/settings/list.rs`     | Settings index                                    |
| `DisplaySettingsPage`  | `pages/settings/display.rs`  | Temperature unit and panel brightness             |
| `WifiPage`             | `pages/wifi/panel.rs`        | Link state, networks in range, rescan, forget     |
| `PasswordPage`         | `pages/wifi/password.rs`     | On-screen keyboard for a network's password       |

**Home and navigation.** There is one home page on every panel, `FacePage`. On a round panel it is a honeycomb of seven equal circles that fills the glass (`face_layout.rs`): the five sensors as complications (reading, unit, short name, a 270° ring filled to the reading's place in its range and coloured by its quality), a device complication at the bottom (menu, battery) and a hub disc in the centre with the verdict for the room. On a rectangular panel the same six complications sit in two rows of three with the verdict as a chip between them. A missing sensor's complication is grey and reads `--`, and the hub then says how many sensors are missing instead of giving a verdict.

- Home: tap a complication → that sensor's `DialPage`; tap the hub → the dial of the sensor behind the verdict (diagnostics while sensors are missing); tap the device complication → settings.
- Dial: swipe or tap the left/right edge → previous/next sensor (pager dots sit in the gauge's opening); tap the middle → `TrendPage`; tap the top → home.
- Trend: tap the chevron under either end of the plot (or anywhere in that half of the page) → shorter/longer window (`Action::SetTrendWindow`); tap the header → back to the dial.
- Settings: a scrolling list of rows (Wi-Fi, Display, Diagnostics, Pattern), each opening its panel; a drag scrolls, a tap on a row opens it; the header goes back. Lists (`ui::list::ScrollList`) change nothing on press, scroll on drag past `TAP_SLOP_REF_PX` and select on release, so the display manager's tap guard never swallows a scroll.
- Wi-Fi: the link row, a scan row (tap to scan again), the networks in range (signal bars, a lock on secured ones) and, with a network saved, a forget row; it scans when it opens. Tap a secured network → `PasswordPage`; tap an open one → joins at once (`Action::JoinNetwork`). The header goes back.
- Password: printable ASCII on four layers (`abc`, `ABC`, `123`, `#+=`) plus Del and Join; keys act on press. Tap the field to show or hide the password. Join needs 8 to 63 characters; it shows `Joining...`, returns to the Wi-Fi panel when the join works, and stays with the reason (e.g. `Wrong password`) and the typed text when it does not. The header cancels. Keys are smaller than a touch target on purpose (48 px on the 466 px panel; see `ui/keyboard.rs`).
- Display: tap a half of the temperature control → that unit (`Action::UpdateTemperatureUnit`); tap the minus or plus half of the brightness control → one level dimmer or brighter (`Action::UpdateBrightness`), with a pip lit per level; the header goes back. Each half's touch target reaches up over its caption.
- Diagnostics: tap below the header → next section (Sensors, Motion, Device, I2C bus, Storage and network, Performance, Last panic); the header goes back.
- Test pattern: touching it moves the marker; the Exit button goes back. `pages::back_target` is the one definition of where back leads.

`PageId` carries the sensor (`Dial(SensorType)`, `Trend(SensorType)`) and the network (`WifiPassword(NetworkName)`). Nothing on screen animates continuously.

### Brightness

The panel brightness is set by hand on the Display settings page; nothing changes it on its own, and the light sensor plays no part.

- `config::BrightnessLevel` has five levels (`Lowest`, `Low`, `Medium`, `High`, `Full`; the default is `Full`) and lives in `DeviceConfig` next to the temperature unit. `BrightnessLevel::panel_value` maps a level to what the panel is set to, on a scale of 0 (off) to 255 (full): 32, 64, 112, 176, 255. No level turns the panel off.
- `display_manager::PanelBrightness` (`set_panel_brightness(u8)`) is the trait a board's `Display` implements. `DisplayManager` calls it when a page returns `Action::UpdateBrightness`, and stores the level in `app_state.device_config`. A panel that refuses logs an error.
- **Saved on the SD card**: `DeviceConfig` lives in `config.bin` (a postcard `Config`, which also holds the saved Wi-Fi network). `setup_app_state` loads it at boot (`AppState::load_device_config`), before `bin/main.rs` hands `app_state.device_config` to `DisplayManager::apply_config`, which sets the panel to the configured level. A page's change goes through `AppState::set_device_config`, which rewrites the file. A missing, empty or damaged file loads as the defaults, and loading never writes. Without a card a change lasts until the next boot; `config.bin` is written whether or not the time is known. The bytes-to-configuration functions are `config::saved_device_config` / `with_device_config`.
- `DeviceConfig` is encoded positionally (postcard). A new field goes at the end with `#[serde(deserialize_with = "or_default")]`, so a shorter saved configuration still loads.
- The simulator shows the level on the page and does not dim its window.

### Diagnostics

`baro-core/src/diagnostics/` holds what the device knows about itself, as plain data that is tested on the host.

- **`DEVICE_STATUS`** (`DeviceStatusStore`) is the one shared `DeviceStatus`: firmware version, uptime, reset cause, last panic, expected I2C devices, SD card, Wi-Fi link and address, time source, heap, battery, answering sensors, frame timing and the motion reading. Every field is an `Option` (or an empty list) until something reports it, and the page writes `--` for `None`. Firmware tasks call `DEVICE_STATUS.update(|status| ...)`; `status_task` starts before the network is joined, refreshes uptime and heap every `STATUS_REFRESH_INTERVAL_SECS` (`wifi_link_task` does the same for the Wi-Fi link once the network stack exists) and sends `DisplayRequest::RefreshStatus`, on which the display manager hands the active page a snapshot as `PageEvent::DeviceStatus`. The simulator builds the same struct in `mock.rs`.
- **Motion**: `DeviceStatus::motion` is a `MotionReading` (acceleration in g and angular rate in degrees per second on X, Y, Z, as the chip reports them, with no offset taken out). On a board with an IMU (`Board::imu`), `motion_task` reads it every `MOTION_READ_INTERVAL_MS`, each read bounded by `MOTION_READ_TIMEOUT_MS`; a read that fails or does not finish makes the reading `None` and is logged once, when the failures start. After each read the task sends `DisplayRequest::RefreshStatus` only while the display channel is empty, so refreshes never queue up in front of touches. The diagnostics page redraws for a new motion reading only while its Motion section is on screen, which shows the six values in a table; on the other sections neither a motion reading nor the timing of the frame just drawn is a reason to draw again. Motion readings are not part of `values[]` and are not stored.
- **Panics** (`bin/main.rs`, `crash.rs`): the handler logs `PANIC at <file>:<line>: <message>`, stores that text in RTC fast memory (`#[ram(unstable(rtc_fast, persistent))]`, which a software reset keeps and a power cycle clears), waits `PANIC_REBOOT_DELAY_MS` and calls `esp_hal::system::software_reset()`. CPU exceptions reach the same handler. A second panic while reporting resets at once.
- **Reset reason**: at boot the firmware logs `Reset reason: <cause> (<SocResetReason>)` from `esp_hal::system::reset_reason()` and, after a panic, `Last panic: <text>`. A software reset with a stored panic record is reported as `panic`.
- **Frame timing**: `DisplayManager` takes a microsecond clock (`MicrosClock`) from the platform, times page drawing and the flush of every frame, logs `Frame timing: frames N, draw avg A ms max B ms, flush avg C ms max D ms, largest box WxH` every `FRAME_LOG_INTERVAL_SECS` in which a frame was drawn, and publishes the last frame and interval in `DeviceStatus::frames`. `FrameBuffer::flush` returns the size of the box it sent.
- **Heartbeat**: `status_task` logs `Heartbeat: up N s, heap U KiB used F KiB free, internal I KiB free, sensors A/T, Wi-Fi <state>, SD <state>` every `HEARTBEAT_INTERVAL_SECS` (`diagnostics/heartbeat.rs` formats it). A heartbeat that stops means the device hung.
- **Bus and sensor reads**: after each heartbeat but the first (which only starts the count, leaving the boot scan out), `bus_report.rs` logs `I2C bus: busy P % of N s | 0x44 SHT40 T x, H ms, max M ms | ...` (every transfer is counted per address with the time it held the bus, by `AsyncI2cDevice` into `diagnostics::I2C_BUS_USAGE`) and one `Sensor reads:` line per sensor: reads answered, failed, given up and starts dropped, the shortest and longest time between starts, how late a read started against its timeline and how long reads took (`diagnostics::SENSOR_READ_STATS`).
- **Looking at a running device** (board on USB, through its built-in JTAG; only one probe-rs process can hold it, so stop `make run` first): `make attach` follows the RTT log without restarting the firmware, and prints what is still in the log buffer first. `make device-shot` (`scripts/device_shot.py`) reads `BARO_FRAME_DUMP` (`frame_dump.rs`: address, width and height of `FrameBuffer`'s shown frame) from the device, then the pixels, and writes a PNG. It shows what the firmware last sent to the panel, not the glass, and the ELF must be the build on the device.
- **Driving a running device** (same probe, same one-process rule): `make device-goto PAGE=<name>`, `make device-tap X=<px> Y=<px>` and `make device-swipe X1= Y1= X2= Y2=` (`scripts/device_ctl.py`) write a command into `BARO_DEBUG_MAILBOX` (`debug_mailbox.rs`), a block of words in RAM that the firmware polls every `MAILBOX_POLL_INTERVAL_MS`. A page is shown with the same `DisplayRequest::NavigateToPage` the firmware uses; a tap or swipe is sent as `DisplayRequest::HandleTouch` press / drag / release events, so the pages' own touch handling runs. The script checks the mailbox's magic word on the device before it writes (a different build than the ELF is refused), waits for the firmware to echo its request id with a result, and exits non-zero with the reason when the firmware rejects the command (unknown command or page code, a coordinate off the panel or under the round bezel). `make device-ls` and `make device-pull FILE=<name>` read the SD card through the firmware: the listing, or a file `DATA_BYTES` at a time, is put in `BARO_DEBUG_DATA` (length and total in `BARO_DEBUG_DATA_INFO`) and the script reads it from RAM, so the card never leaves the device; names are 8.3 and only the root directory is read. `make device-history` pulls a rollup file and prints its records as readings (`scripts/device_history.py`, which mirrors the `Rollup` / `RawSample` layouts and the sensors' stored scales). `make device-panic` makes the firmware panic on purpose (acknowledged before it panics), which exercises the panic record, the reboot and the `panic` reset cause; `make attach` started straight after it follows the log across the reboot. It returns about a second after the command is taken, so `make device-shot` straight after shows the result. Word layout, command and page codes and decoding are plain data in `baro-core/src/diagnostics/debug_command.rs`, mirrored in the script. The mailbox exists only with the `debug-mailbox` cargo feature: `make fw`, `make run`, `make fw-bench`, `make fw-check` and `make fw-clippy` turn it on (the last two also cover the build without it); `make fw-release` / `make run-release` and the release workflow leave it out, and the script says so when the ELF has no mailbox. `make device-bench FRAMES=<n>` redraws the page on screen `n` times (at most `MAX_BENCH_FRAMES`) and prints the least and the median time of each stage: the clear, the page's drawing, the comparison with the shown frame and the send of a whole frame (`diagnostics/render_bench.rs`; the script stays off the probe while it runs, since reading memory halts the CPU); see Measuring rendering for several pages at once and the profile of a frame. `make device-last-frame` prints the draw and flush time of the last frame drawn and the size of what it sent.
- `BOOT_PAGE` in `bin/main.rs` opens a chosen page after boot (for example `Some(PageId::TestPattern)`) in place of home, for a board whose touch does not work yet.
- No watchdog is armed: SD card access is blocking SPI under the app-state lock and its worst-case stall is not known.

### Measuring rendering

Tools for performance work, so a measurement starts with instruments instead of throwaway probes. None of it is in a release image: `make fw-release-check` (what CI's firmware build runs) builds the release firmware and fails if the ELF holds a mailbox, benchmark or profiler symbol (`BARO_DEBUG_MAILBOX`, `BARO_DEBUG_DATA*`, `BARO_RENDER_PROFILE`, `RENDER_BENCH_REPORT`, anything under `render_profile` or `debug_mailbox`) or their log text (`scripts/check_release_elf.py`, which reads the symbol table with `scripts/device_probe.py`'s ELF reader, so no binutils are needed). Run it by hand on a `fw-bench` ELF to see it fail.

- **Builds.** `make fw-bench` is the release build (same LTO and opt-level, through the `fw-bench` cargo profile that inherits `release`) with the `render-profile` feature, which also turns on `debug-mailbox`. It lands in `target/xtensa-esp32s3-none-elf/fw-bench/`, never in `release/`, so `make fw-release` and the release workflow can never pick it up; every `attach` / `device-*` target finds it with `FW_PROFILE=fw-bench`. Time release-speed code on `fw-bench`, not on a debug build. `make device-flash FW_PROFILE=<debug|release|fw-bench>` flashes the ELF already built (`probe-rs download`, then `probe-rs reset`; it builds nothing) and runs `device_ctl.py wait-ready`, which polls until the firmware answers a last-frame request with a drawn frame (`READY_TIMEOUT_SECS`, 60 by default). It then waits `READY_SETTLE_SECS` (15) more: the first frame is drawn before any sensor has a reading, and the home page without readings draws in 37 ms where it takes 61 ms with them, so a benchmark taken at once would be wrong. The magic word alone proves nothing after a reset, since RAM still holds the previous run's. A release ELF has no mailbox, so it is flashed and reset without the wait.
- **Benchmark.** baro-core's `render-bench` feature (on with `debug-mailbox`) holds `DisplayRequest::Benchmark`, `DisplayManager::benchmark` and `RENDER_BENCH_REPORT`; without it they do not exist, which keeps the benchmark out of release images. `make device-bench-pages PAGES="home dial-co2 trend-co2 diagnostics settings" FRAMES=12 LABEL=<name>` (`scripts/device_bench.py`, which calls `device_ctl.py`'s functions) shows each page, reads the navigation frame's draw and flush time (last-frame) and runs the benchmark, prints one table of medians (page by stage: clear, page draw, compare, send whole, nav draw, nav flush) and saves everything to `target/device-bench/<LABEL>.json` with `git describe`, `FW_PROFILE` and the frame count. `LABEL` defaults to `git describe`. `make device-bench-compare BEFORE=<label> AFTER=<label>` prints before -> after and the ratio for every cell. The script reads stage and section lines from the firmware's text generically, so the stage list is defined once, in `RenderBenchReport`'s `Display`; `make scripts-test` (part of `make test`) pins the parser to the strings the Rust tests pin.
- **Where the cycles go.** `diagnostics/render_profile.rs`: with baro-core's `render-profile` feature, each `let _section = render_profile::enter(Section::...)` adds its calls and CPU cycles to `BARO_RENDER_PROFILE`; without it, `enter` returns a zero-sized guard with no `Drop`, the module has no statics and the marks compile to nothing (the release image's drawing functions are byte for byte the size they were without them). Sections: clear, disc, arc, arc-edge (`ArcCoverage::draw_edge`; its calls are runs of edge pixels, not pixels), arc-solid (`draw_solid`), arc-caps (`draw_caps`), rounded-rect, line, text (`Font::draw`), chart, compare (`FrameBuffer::changed_in_row`), send (`send_band`, `flush_all`). They nest and are inclusive (arc includes its edge, solid and cap sections; caps drawn from a solid run count in arc-solid too), and a mark's own cost, two counter reads and a store, lands in its parent; the stage times of a `fw-bench` run include those costs (one mark per compared row, one per arc edge run), so compare a `fw-bench` run with another `fw-bench` run. The benchmark resets the totals before its frames and appends them per frame (calls, cycles, ms at the CPU clock) to its report; `device_bench.py` prints and saves them as a second table. The clock is a `fn() -> u32` the platform registers once (`register_cycle_counter`); the firmware registers `xtensa_lx::timer::get_cycle_count` (CCOUNT, read through a safe function, so no `asm!`) in `cycle_counter.rs`. CCOUNT counts on the core that reads it, interrupts included, and wraps every 18 s at 240 MHz; sections take wrapping differences. Add a section by extending `Section` and `Section::ALL` and putting one `enter` line at the top of the function. This is how PR #140 found that the home page's arcs took 11.3 M cycles per draw, 6.6 M of them in about 19,700 edge pixels.
- **Rendering must not change by accident.** `make sim-shots-baseline` on the commit before a change renders every page for `round-466`, `320x240` and `round-466 --missing co2` into `target/sim-shots-baseline/`; `make sim-shots-compare` on the change renders them again into `target/sim-shots-current/` and byte-compares every PNG, printing `N shots, M differ` per profile and the differing, new or missing files, and exits non-zero on any difference (`scripts/sim_shots.py`).

### Voice

The device is silent unless something matters; the voice is for rare character sounds.

- **`baro-core/src/audio/`** — `Sound` (`HappyChime`, `Acknowledge`, `SadTone`) is a short note sequence, not recorded samples. `Synth` renders one incrementally into signed 16-bit mono PCM at `VOICE_SAMPLE_RATE_HZ` (16 kHz) with a 5 ms attack / 12 ms release envelope per note and a `Volume` (percent); integer-only, sine from a compile-time table. Host-tested.
- **Requesting a sound** — any task calls `baro_core::audio::request_sound(Sound::HappyChime)`; it never blocks. **Policy: drop, never queue.** A request made while a sound plays is discarded when it ends.
- **`drivers/max98357a.rs`** — I2S0 (Philips, 16-bit, `Channels::MONO` so both slots carry the same sample) streamed through a `DmaTxStreamBuf` ring (`STREAM_BUFFER_BYTES` = 8 KB = 256 ms, 1 KB descriptors) in internal RAM. SD (shutdown) is high only while a sound streams; each sound is padded with 10 ms of silence either side to cover the amplifier's 7.5 ms max turn-on. The ring is rebuilt for every sound because esp-hal never resets a stream buffer's pre-fill position.
- **Audio task** (`voice.rs`, spawned in `bin/main.rs` when `Board::speaker` is `Some`). `PLAY_BOOT_CHIME` in `bin/main.rs` plays the chime once after boot as a wiring check — a bring-up aid to turn off once the speaker is confirmed.
- The simulator has no audio output.

### Networking & time
- **One task owns the radio** (`baro-firmware/src/wifi.rs`, `Radio`). Pages ask through `baro_core::wifi::request(WifiCommand::{Scan, Join(Credentials), Forget})` (a channel of `COMMAND_QUEUE_DEPTH`; a full queue drops the request with a warning); the display manager turns `Action::{ScanNetworks, JoinNetwork, ForgetNetwork}` into those. The task carries requests out one at a time, since the driver's calls must not overlap, and publishes `WifiState` (link `Idle` / `Joining` / `Connected` / `Failed { reason }`, scan state, the networks heard, the saved network, a count of join attempts) in `WIFI_STATE`, mirrors the link in `DEVICE_STATUS.wifi` and sends `DisplayRequest::RefreshWifi`; the display manager hands the page `PageEvent::Wifi` when the state's revision changed.
- **Saved network:** `config.bin` (`Config.internet`), loaded by the Wi-Fi task at boot (`AppState::load_saved_network`) and joined without holding boot up; with none saved the device boots straight to home, offline. A join that works saves the network (`AppState::save_network`); Forget leaves it and clears it. Nothing is compiled in. The passphrase is never logged (`Passphrase`'s `Debug` hides it, the display manager leaves touch positions out of the log on the keyboard, the debug mailbox logs touches without coordinates); network names may be logged.
- **Bounds:** joining waits at most `JOIN_TIMEOUT_SECS` (20 s), DHCP `DHCP_TIMEOUT_SECS` (20 s), a scan `SCAN_TIMEOUT_SECS` (10 s), leaving `DISCONNECT_TIMEOUT_SECS` (5 s), NTP `TIME_SYNC_TIMEOUT_SECS` (20 s). The driver's reason a join ended becomes a `JoinFailure` (a failed handshake is `WrongPassword`). Off the saved network, the task tries it again every `REJOIN_INTERVAL_SECS` (60 s). A scan keeps at most `MAX_SCAN_RESULTS` (12) networks, strongest first, one per name, hidden ones left out.
- **Station config:** no passphrase joins as open; one joins as WPA2 personal, which ESP-IDF takes as the weakest mode to accept (whether WPA3-only networks join is not yet checked on hardware). A WPA passphrase is 8 to 63 printable ASCII characters.
- **Time:** after a join, NTP over UDP (pool.ntp.org, time.google.com fallback); the time goes to `RtcWriter` (`clock::offer_network_time`), which writes it to the DS3231 on the bus executor (given up after `RTC_WRITE_TIMEOUT`) and hands it to `TimeKeeper`, written or not, which sets the clock. Only a time from `EARLIEST_PLAUSIBLE_UNIX_SECS` to `LATEST_PLAUSIBLE_UNIX_SECS` (30 years later) is taken from NTP or the DS3231 (`diagnostics::is_plausible_unix_time`); another is logged and ignored, and never written to the DS3231. Once set, the clock (`clock.rs`) only moves forward, so stored timestamps never go backwards; a later NTP answer behind it leaves it as it is.
- DHCP via `embassy-net`; the stack exists from boot and runs DHCP whenever the station is on a network.
- `SimpleTimeSource` converts Unix timestamps to FAT format for the SD layer.

### Boards
Exactly one module under `crates/baro-firmware/src/board/` is compiled in; each exports the same items (`DISPLAY_PROFILE`, `Display`, `SdCardSpi`, `Touch`, `Imu`, `BatteryGauge`, `I2C_DEVICES`, `Resources`, `board_resources!`, `init`). `Display` is a `DrawTarget` that also implements `baro_core::display_manager::PanelBrightness`. Optional hardware is an `Option` on `Board` (`battery`, `speaker`, `imu`), `None` on boards without it. Nothing outside `board/` may name a pin, display controller or touch chip.

Each board is a cargo feature; exactly one must be enabled and the Makefile's `BOARD` picks it. There is one board today.

- **Waveshare ESP32-S3-Touch-AMOLED-1.43** (default; `board-amoled-143` feature / `BOARD=amoled-143`): ESP32-S3R8 + 16 MB flash, 466×466 round AMOLED over QSPI (GPIO9–14, reset GPIO21), FT3168 touch, QMI8658 IMU, PCF85063 RTC (unused; time comes from the DS3231), I²C on GPIO47/48, microSD on its own SPI bus (GPIO38–41), battery sense on GPIO4 through a 200k/100k divider.
  - **AMOLED controller** is an SH8601 or a CO5300 depending on production lot. `drivers/qspi_amoled` reads ID1 at boot (as Waveshare's examples do) and falls back to the CO5300; `AMOLED_CONTROLLER` in the board module can pin one. The CO5300 needs even-aligned windows (the framebuffer always flushes 2 px aligned regions) and a 6 px column offset.
  - The panel reset line also resets the touch controller, so touch is initialized after the display.
  - **Voice:** external MAX98357A breakout on the GPIO header: BCLK GPIO16, LRCLK GPIO17, DIN GPIO18, SD (shutdown) GPIO6; I2S0 on DMA_CH1.
- **Main board** (`hardware/`, tscircuit): not a firmware target. It uses the Waveshare board's GPIO assignment (`hardware/src/pins.ts`; change both together) and carries the sensors, DS3231, QMI8658A, MAX98357A (supplied from VSYS), microSD and a 200k/100k battery divider. It has no display connector, so `BOARD_ORDERABLE` in `hardware/src/orderable.ts` is `false` and `make hw-release-gate` (first step of the hardware release workflow) fails. A firmware board module is added when the board carries a display.
- **PSRAM** — 8 MB, used for framebuffer allocation.
- **Internal RAM** — two heaps in `bin/main.rs`: `INTERNAL_HEAP_BYTES` and `RECLAIMED_HEAP_BYTES` (the RAM the bootloader used, `#[esp_hal::ram(reclaimed)]`). Small allocations fill internal RAM before PSRAM. The radio starts at every boot, whether or not a network is saved, and takes about 47 KB of it, about 56 KB once connected. The heartbeat is followed by `Internal RAM low: ...` when less than `INTERNAL_FREE_MINIMUM_BYTES` is free.
- **esp-radio** is on a `1.0.0-beta` release, the only one compatible with esp-hal 1.2.

## Desktop simulator

`baro-simulator` (`crates/baro-simulator/src/main.rs`) renders the exact same `baro-core` UI on desktop via SDL2, for any display profile (`--profile round-<N> | <W>x<H>`, default `320x240`; `--scale <n>`). Pages are built through the same `PageWrapper::create` factory the firmware uses. Deterministic mock sensor data and device status, keyboard page navigation (`1` home, `2`-`6` the dials, `T` the trend of the dial on screen, `7` settings, `8` display settings, `9` diagnostics, `P` the test pattern, `0` the Wi-Fi panel, `K` the password keyboard, `Q` quit), mouse press/drag/release forwarded as touch events (a drag scrolls lists); on round profiles the bezel area is hatched. The Wi-Fi panel runs against a mock radio (`wifi_mock.rs`) with made-up networks; `baro-sim-pass` joins a secured one. `--screenshots <dir>` renders every page headlessly to PNG (the display settings twice: at full brightness and dimmed; settings and the Wi-Fi panel scrolled; the Wi-Fi panel scanning, joining, failed and connected; the keyboard on each layer and after a wrong password). `--missing <sensors>` makes sensors report no reading and `--intermittent <sensors>` makes them drop out for the last minute of every five (comma-separated slugs such as `co2,temperature`); pass them through make with `SIM_ARGS`, e.g. `make sim-shots PROFILE=round-466 SIM_ARGS="--missing co2"`. This is the primary place to iterate on UI changes without flashing.
