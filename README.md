# baro-rs

[![CI](https://img.shields.io/github/actions/workflow/status/trevorflahardy/baro-rs/rust_ci.yml?branch=master&label=firmware%20CI)](https://github.com/trevorflahardy/baro-rs/actions/workflows/rust_ci.yml)
[![Hardware CI](https://img.shields.io/github/actions/workflow/status/trevorflahardy/baro-rs/hardware_ci.yml?branch=master&label=hardware%20CI)](https://github.com/trevorflahardy/baro-rs/actions/workflows/hardware_ci.yml)
[![Milestones](https://img.shields.io/github/milestones/all/trevorflahardy/baro-rs)](https://github.com/trevorflahardy/baro-rs/milestones)
[![Open issues](https://img.shields.io/github/issues/trevorflahardy/baro-rs)](https://github.com/trevorflahardy/baro-rs/issues)
[![Last commit](https://img.shields.io/github/last-commit/trevorflahardy/baro-rs/master)](https://github.com/trevorflahardy/baro-rs/commits/master)
[![Rust](https://img.shields.io/badge/rust-1.95%2B-orange.svg)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-ESP32--S3-blue.svg)](https://www.espressif.com/en/products/socs/esp32-s3)
[![License](https://img.shields.io/badge/license-noncommercial-green.svg)](#license)

**Baro is a small, round companion with a pair of eyes that feels the world around it.**

Clip it to a backpack and it counts every metre you climb. Leave it on a shelf
and it watches the air you breathe. Shake it and it gets dizzy. Take it out in
the cold and it shivers. It stays quiet unless something is actually wrong, and
then it is loud.

Under the face it is a serious instrument: a Rust firmware for the ESP32-S3
that samples a growing set of sensors, keeps years of history on a microSD
card, and is built to run unattended for a very long time.

This README is the project's roadmap.

<p align="center">
<img width="200" alt="Home face with every reading on the round AMOLED" src="https://raw.githubusercontent.com/trevorflahardy/baro-rs/c75a30bca44184f0d4b69197012cfbbc2352d947/pr-ui-466/after/round-466-home.png" />
<img width="200" alt="Temperature dial on the round AMOLED" src="https://raw.githubusercontent.com/trevorflahardy/baro-rs/c75a30bca44184f0d4b69197012cfbbc2352d947/pr-ui-466/after/round-466-dial-temperature.png" />
<img width="200" alt="Pressure trend on the round AMOLED" src="https://raw.githubusercontent.com/trevorflahardy/baro-rs/c75a30bca44184f0d4b69197012cfbbc2352d947/pr-ui-466/after/round-466-trend-pressure.png" />
<img width="200" alt="Diagnostics on the round AMOLED" src="https://raw.githubusercontent.com/trevorflahardy/baro-rs/6dd11a7612d8f9dc6acb66cc2240f7be17617e47/pr-bringup/round-466-diagnostics-sensors.png" />
</p>

*The instrument UI as it stands today, rendered by the desktop simulator for
the 466 px round AMOLED.*

---

## What Baro is

Baro has three jobs, and one personality that ties them together.

| | |
|---|---|
| **A companion** | A cute animated character that lives on a round screen. Almost always just eyes. It reacts to motion, temperature, light, air and to other Baros. Fun for children, not embarrassing for adults. |
| **A home guardian** | It watches indoor air (CO₂, and later VOCs and more). When the air gets bad it gets visibly unhappy. When it gets dangerous it sounds an alarm you cannot miss. |
| **A trail buddy** | On a hike it records where you went, how far, how high and how fast you climbed, warns you when the weather is turning, and adds it all to a lifetime tally. |

### Principles

1. **Face first, numbers on demand.** The default screen is the character.
   Graphs and statistics are one long-press away, never in the way.
2. **Silent unless it matters.** No beeps, no notifications, no nagging. Sound
   is reserved for things that are actually wrong, and for the very rare
   moment worth celebrating.
3. **Battery life is a feature.** Days to weeks on a charge, not hours. Baro
   keeps hours like you do: it sleeps through the night and other quiet
   stretches with the screen off, and wakes when it is touched, moved, or
   needed.
4. **Tough.** It gets dropped, rained on, left in a hot car and handled by
   kids. Water resistant, shock tolerant, and built to hang off a backpack.
5. **It updates itself.** Firmware arrives over Wi-Fi, safely, with rollback.
   Nothing about the product should require a USB cable after day one.
6. **Local first.** Your location history and the air in your home stay on the
   device unless you choose otherwise. No account, no cloud requirement.
7. **Settle the hardware once, then it is all firmware.** Choose every sensor
   and part the vision needs up front, put them on one board, and freeze it.
   After that, every new behaviour arrives as a software update.
8. **A statistics compounder.** Everything it senses is kept, rolled up and
   added to lifetime totals. The longer you own it, the more it knows.

---

## The experience

### The face

Two expressive, cartoon-style eyes on a round display. No mouth, no text, no
status bar, 99% of the time. The eyes are driven by a small mood engine fed by
the sensors:

| What happens | How Baro reacts | Needs |
|---|---|---|
| It gets very cold | Shivers, tints blue | Temperature |
| It gets very hot | Droopy, flushed, sweating | Temperature |
| Room gets stuffy (CO₂ rising) | Drowsy, yawning, heavy eyelids | CO₂ |
| Lights go out | Gets sleepy, dims, falls asleep | Light |
| Night and quiet hours | Asleep, screen off; a touch or a nudge wakes it | Clock, accelerometer |
| Morning light | Wakes up, stretches | Light, clock |
| Pressure falling fast | Worried glances upward: rain is coming | Pressure |
| You touch it | Looks at your finger, blinks | Touch |
| Battery low | Tired, slow blinks | Fuel gauge |
| You shake it | Dizzy, spiralling eyes | Accelerometer |
| You tilt or carry it | Pupils slide with gravity, look around | Accelerometer |
| It is dropped | Startled, then relieved | Accelerometer |
| Cooking smoke, fumes | Squinting, upset until the air clears | VOC / particulates |
| Long-press | A short buzz, then the statistics open | Haptic motor |
| Another Baro is nearby | The eyes notice, visit, and come back | BLE / ESP-NOW |

### Home guardian

- **Mood follows air quality.** Stuffy room: Baro droops. Open a window: it
  perks up as the numbers fall. The reward loop is the point.
- **Escalating alerts.** Unhappy face first, then haptics, then a piercing
  alarm for readings that are a real problem. The alarm sounds even when Baro
  is asleep.
- **Ventilation insight.** How quickly CO₂ falls after a window opens says how
  well a room actually airs out.
- **Comfort and building health.** Dew point, mould risk from sustained
  humidity, heat stress, light exposure over the day.

### Trail buddy

- **Track.** Where you went, distance, duration, pace.
- **Elevation.** Total ascent and descent, current rate of climb, highest
  point. Barometric altitude is far smoother than GPS altitude, so the two are
  fused: GPS anchors it, the barometer provides the detail.
- **Weather sense.** A sustained pressure drop means a front is coming. On the
  move, a pressure change can also just mean you climbed, so position and
  motion are used to tell the two apart.
- **Lifetime odometer.** Total distance ever travelled, total metres climbed,
  coldest and hottest moment, highest place it has ever been.
- **Trip summaries.** Start a hike, end a hike, get a card with the numbers.
  Tracks export as GPX.
- **Way back.** The eyes simply look toward the trailhead.
- **SOS.** Stranded or hurt, hold Baro down and it screams: a dedicated alarm
  sounder repeats the SOS pattern, far louder than a voice, while the screen
  flashes.

### Buddies: more than one Baro

- **Same home, different rooms.** Two Baros on the same Wi-Fi find each other
  and compare: which room is stuffier, warmer, darker, and how air moves
  between them.
- **Friends.** Bring two Baros close and they notice each other. Bump them
  together and they become friends: each one feels which side the knock came
  from, so the eyes of one leave through that edge, arrive on the other's
  screen through the matching edge, play, and hop back. The Baro with the
  lower serial number visits first.
- **Away from Wi-Fi.** Devices talk directly, so two hikers' Baros still know
  about each other on the trail.

### The statistics layer

Long-press the face, feel a short buzz, and the instrument appears: a dense,
high-resolution interface built for a round, high pixel-density screen. Small
ring gauges, sparklines, and the ability to drill from "today" down to a
single reading or out to a whole year.

Smooth shapes, real typography and animation throughout: the same visual
quality as the face.

---

## Status

Baro is in active development. **Working today:**

- Temperature, humidity, CO₂, light and pressure sensing, plus a real-time
  clock, all on one I²C bus
- 10-second sampling into multi-tier rollups (5-minute, hourly, daily) on
  microSD, designed for years of retention
- Touch UI: a watch-face home with every reading, a dial per sensor, trend
  graphs over seven time windows, diagnostics, display test pattern, settings
- Wi-Fi with validated NTP time sync, and an RTC fallback so it runs fully
  offline
- A resolution- and shape-independent UI layer (rectangular or round panels)
- A desktop simulator that renders the real UI for any panel
- A main board in progress as code in [`hardware/`](hardware/): power,
  sensors, IMU, voice amplifier and microSD are drawn; it is not orderable
  until its display connector is added
- Firmware running on the Waveshare ESP32-S3-Touch-AMOLED-1.43 bench board
  (466 px round AMOLED) with all five sensors, the clock and microSD wired
- Tools to watch and drive a running device from the host: live logs,
  screenshots, page navigation and touches over the board's USB-C

**Ahead:** everything in the [roadmap](#roadmap), starting with the hardware.

---

## Hardware

One board, one enclosure, everything on it.

| Capability | Part | Why |
|---|---|---|
| Brain | ESP32-S3 (Wi-Fi, BLE, ESP-NOW, 16 MB flash, 8 MB PSRAM) | Radios for updates, friends and a phone link; memory for a full framebuffer |
| Display | 1.43" 466×466 round AMOLED, 325 PPI (CO5300, QSPI), CST820 touch | Watch-sized; smooth eyes and small gauges; a mostly-black face costs very little power |
| Temperature, humidity | SHT40 | Comfort, hot and cold reactions, dew point |
| CO₂ | SCD41 | Stuffiness and ventilation |
| Pressure | BMP388 | Altitude, rate of climb, incoming weather |
| Light | BH1750 | Sleep and wake, light exposure |
| Air quality | Sensirion SGP41 VOC/NOx sensor (I²C 0x59); particulates as an option | Cooking, fumes, smoke |
| Motion | QMI8658 accelerometer + gyroscope | Shake, tilt, drop, bump side; lets the device sleep until it is moved |
| Heading | QMC5883P magnetometer (I²C 0x2C) | Compass, "look toward home" |
| Position | u-blox MAX-M10S GNSS receiver (I²C 0x42) + passive ceramic patch antenna | Tracks, distance, speed, sunrise and sunset |
| Clock | DS3231 with backup cell | Correct time with no network |
| Voice | MAX98357A amplifier, small 8 Ω speaker | Character sounds; a rare happy chime |
| Alarm | Piezo sounder | Piercing alarm for dangerous air and trail SOS |
| Haptics | DRV2605L driver (I²C 0x5A) + vibration motor | Long-press feedback, silent alerts |
| Storage | microSD | Years of history and every track |
| Power | LiPo, USB-C charging, fuel gauge, switchable sensor rails | Days to weeks per charge and an honest battery percentage |
| Enclosure | 3D-printed, water resistant, rugged, clip or lanyard loop | Lives on a backpack |

**Enclosure constraints that shape the PCB:**

- Air sensors need airflow; a rugged, splash-proof case wants to be sealed.
  Vented membranes and sensor placement at the edge of the board resolve this.
- The temperature sensor must be kept away from the ESP32, the charger and the
  display, or Baro will always think it is warmer than it is.
- The light sensor needs a window, the speaker and sounder need ports, and the GNSS
  antenna needs a clear view of the sky and a keep-out area on the PCB.
- A device meant for children needs a protected battery, no detachable small
  parts and no sharp edges.

### Development bench

The table above is what goes on the Baro PCB. Firmware is developed and
tested on this bench, which stands in for it:

| Bench item | Stands in for |
|---|---|
| Waveshare ESP32-S3-Touch-AMOLED-1.43 | Brain, display, touch, motion sensor, microSD |
| SHT40, SCD41, BMP388, BH1750 and DS3231 breakouts | Sensors and clock |
| MAX98357A amplifier breakout, small 8 Ω speaker | Voice |
| Breadboard and 22 AWG solid-core wire | The PCB's traces |

Every sensor shares the board's single I²C bus; each has its own address, so
they are simply wired in parallel:

| Board pin | Every sensor breakout |
|---|---|
| 3V3 | VIN / 3V3 |
| GND | GND |
| SDA (GPIO47) | SDA |
| SCL (GPIO48) | SCL |

The board's 4-pin I²C connector carries the same bus (SDA GPIO47, SCL GPIO48).
Follow the labels printed beside it, not the colours of the cable.

Some breakouts label their pins for SPI or have an address pin:

| Breakout | Pin | Connect to |
|---|---|---|
| BMP388 | SCK | SCL |
| BMP388 | SDI | SDA |
| BMP388 | SDO | GND (address 0x76; high gives 0x77, which the firmware does not read) |
| BMP388 | CS | 3V3 or left open (high selects I²C) |
| BH1750 | ADDR | GND (address 0x23; high gives 0x5C, which the firmware does not read) |

On a breadboard, the five holes of a row are joined only on their own side of
the centre gap, and the long power rails are often split halfway along. A
sensor that never answers is usually on the far side of one of those breaks.
Pin order differs between breakouts (several have SCL before SDA), so match
labels, not positions.

The amplifier's wiring is listed under
[Voice wiring](#voice-wiring-waveshare-board).

---

## Roadmap

The plan has two halves. First, **settle the hardware**: decide every part,
prove each one on the bench, and commit to a single board. Then **it is all
firmware**: the features below ship as updates to hardware that already has
everything it needs.

Each phase is a GitHub milestone; its issues are the work, and the progress
shown here is live.

| Phase | What it delivers | Progress |
|-------|------------------|----------|
| **Phase 0: Foundation** | Sensors, storage, touch UI, simulator, board abstraction | ![Phase 0 done](https://img.shields.io/badge/-done-brightgreen) |
| **[Phase 1: Settle the hardware](https://github.com/trevorflahardy/baro-rs/milestone/1)** | Every part chosen, proven on the bench and placed on a single board | [![Phase 1 progress](https://img.shields.io/github/milestones/progress-percent/trevorflahardy/baro-rs/1?label=)](https://github.com/trevorflahardy/baro-rs/milestone/1) [![Phase 1 issues](https://img.shields.io/github/milestones/issues-open/trevorflahardy/baro-rs/1?label=open)](https://github.com/trevorflahardy/baro-rs/milestone/1) |
| **[Phase 2: It looks after itself](https://github.com/trevorflahardy/baro-rs/milestone/2)** | Over-the-air updates, Wi-Fi setup, sleep, saved settings | [![Phase 2 progress](https://img.shields.io/github/milestones/progress-percent/trevorflahardy/baro-rs/2?label=)](https://github.com/trevorflahardy/baro-rs/milestone/2) [![Phase 2 issues](https://img.shields.io/github/milestones/issues-open/trevorflahardy/baro-rs/2?label=open)](https://github.com/trevorflahardy/baro-rs/milestone/2) |
| **[Phase 3: It's alive](https://github.com/trevorflahardy/baro-rs/milestone/3)** | The face, moods, rain detection and derived readings | [![Phase 3 progress](https://img.shields.io/github/milestones/progress-percent/trevorflahardy/baro-rs/3?label=)](https://github.com/trevorflahardy/baro-rs/milestone/3) [![Phase 3 issues](https://img.shields.io/github/milestones/issues-open/trevorflahardy/baro-rs/3?label=open)](https://github.com/trevorflahardy/baro-rs/milestone/3) |
| **[Phase 4: Senses and a voice](https://github.com/trevorflahardy/baro-rs/milestone/4)** | Motion, haptics, the alert ladder and air-quality behaviour | [![Phase 4 progress](https://img.shields.io/github/milestones/progress-percent/trevorflahardy/baro-rs/4?label=)](https://github.com/trevorflahardy/baro-rs/milestone/4) [![Phase 4 issues](https://img.shields.io/github/milestones/issues-open/trevorflahardy/baro-rs/4?label=open)](https://github.com/trevorflahardy/baro-rs/milestone/4) |
| **[Phase 5: The trail](https://github.com/trevorflahardy/baro-rs/milestone/5)** | GNSS tracks, altitude, trips, records, compass and SOS | [![Phase 5 progress](https://img.shields.io/github/milestones/progress-percent/trevorflahardy/baro-rs/5?label=)](https://github.com/trevorflahardy/baro-rs/milestone/5) [![Phase 5 issues](https://img.shields.io/github/milestones/issues-open/trevorflahardy/baro-rs/5?label=open)](https://github.com/trevorflahardy/baro-rs/milestone/5) |
| **[Phase 6: Buddies](https://github.com/trevorflahardy/baro-rs/milestone/6)** | Baros that find, compare with and visit each other | [![Phase 6 progress](https://img.shields.io/github/milestones/progress-percent/trevorflahardy/baro-rs/6?label=)](https://github.com/trevorflahardy/baro-rs/milestone/6) [![Phase 6 issues](https://img.shields.io/github/milestones/issues-open/trevorflahardy/baro-rs/6?label=open)](https://github.com/trevorflahardy/baro-rs/milestone/6) |
| **[Phase 7: Home and beyond](https://github.com/trevorflahardy/baro-rs/milestone/7)** | Smart home, phone link and user plugins | [![Phase 7 progress](https://img.shields.io/github/milestones/progress-percent/trevorflahardy/baro-rs/7?label=)](https://github.com/trevorflahardy/baro-rs/milestone/7) [![Phase 7 issues](https://img.shields.io/github/milestones/issues-open/trevorflahardy/baro-rs/7?label=open)](https://github.com/trevorflahardy/baro-rs/milestone/7) |

### Ideas parked for later

Things the sensor set makes possible that are not yet scheduled live under the
[`parked`](https://github.com/trevorflahardy/baro-rs/issues?q=is%3Aissue+is%3Aopen+label%3Aparked) label.
[![Parked ideas](https://img.shields.io/github/issues/trevorflahardy/baro-rs/parked?label=parked)](https://github.com/trevorflahardy/baro-rs/issues?q=is%3Aissue+is%3Aopen+label%3Aparked)

---

## Architecture

### Workspace Structure

The project is organized as a Cargo workspace with three crates:

```
crates/
├── baro-core/        # Hardware-independent core library
│   └── src/
│       ├── app_state.rs       # Generic application state
│       ├── display_manager.rs # Page rendering pipeline
│       ├── framebuffer.rs     # Framebuffer with dirty tracking
│       ├── pages/             # UI pages (Home, Trend, Settings, …)
│       ├── sensors/           # Sensor traits and driver wrappers
│       ├── storage/           # Rollup engine, SD card abstraction
│       └── ui/                # Rendering, shared look, styling
├── baro-firmware/    # ESP32-S3 binary (production firmware)
│   └── src/
│       ├── app_state/         # Concrete sensor state
│       ├── board/             # Per-board bring-up (Waveshare AMOLED 1.43)
│       ├── drivers/           # Small device drivers (QSPI AMOLED, FT3168, QMI8658, MAX98357A)
│       ├── ntp.rs             # NTP time sync
│       └── bin/main.rs        # Firmware entry point
└── baro-simulator/   # Desktop simulator (SDL2 window)
    └── src/
        ├── main.rs            # CLI entry point
        ├── interactive.rs     # SDL2 event loop
        ├── screenshots.rs     # Headless PNG rendering
        └── mock.rs            # Synthetic sensor data
```

- **baro-core** — `#![no_std]` library containing all platform-agnostic logic.
  Compiles on both Xtensa and standard Rust toolchains.
- **baro-firmware** — ESP32-S3 binary that wires up real hardware peripherals.
- **baro-simulator** — Desktop binary that renders the same pages in an SDL2
  window with synthetic sensor data, no hardware required.

### Key Design Principles

1. **Modularity First** — Each subsystem is isolated with clear boundaries
2. **Type-Safe Hardware** — Compile-time guarantees for sensor indexing and bus access
3. **Error Handling** — Centralized `AppError` type, no panics in production code
4. **Async-First** — Embassy executor for efficient multitasking
5. **Zero Magic** — Explicit, readable code over clever abstractions
6. **Production-Grade** — Designed for years of unattended operation

### Storage Architecture

The storage system is optimized for **long-term operation** on SD cards:

- **Raw samples** (10s interval): the last hour, in RAM only
- **5-minute rollups**: appended to the card (avg/min/max)
- **1-hour rollups**: appended to the card
- **Daily rollups**: appended to the card
- **All-time statistics**: Lifetime min/max/avg, on the card

All data structures use **fixed-size records** with **version headers** for forward compatibility. See [STORAGE.md](STORAGE.md) for detailed design.

---

## Desktop Simulator

Develop and test UI pages without physical hardware. The simulator renders the
same `baro-core` pages inside an SDL2 window using
[`embedded-graphics-simulator`](https://docs.rs/embedded-graphics-simulator).

### Running

```bash
# Install SDL2 (macOS)
brew install sdl2

# Run the simulator (240 px round panel by default)
make sim
make sim PROFILE=round-466   # 466 px Waveshare AMOLED panel
make sim PROFILE=round-360   # any round panel: round-<N>
make sim PROFILE=480x320     # any rectangular panel: <W>x<H>

# Render every page of a profile to PNGs in target/sim-shots/
make sim-shots PROFILE=round-240
```

### Key Bindings

| Key | Page                                   |
|-----|----------------------------------------|
| 1   | Home                                   |
| 2   | Temperature dial                       |
| 3   | Humidity dial                          |
| 4   | CO₂ dial                               |
| 5   | Light dial                             |
| 6   | Pressure dial                          |
| T   | Trend of the dial on screen            |
| 7   | Settings                               |
| 8   | Display settings                       |
| 9   | Diagnostics                            |
| P   | Display and touch test pattern         |
| 0   | Wi-Fi panel                            |
| K   | Wi-Fi password keyboard                |
| Q   | Quit                                   |

Mouse press, drag and release are forwarded as touch events, so lists
scroll with a drag. On round profiles the area hidden by the bezel is hatched
and ignores clicks. The Wi-Fi panel lists made-up networks; the password
that joins a secured one is `baro-sim-pass`.

### What It Simulates

- Page rendering for any display profile, Rgb565 (scaled 2× on-screen)
- Deterministic mock sensor data for every sensor
- Trend pages pre-loaded with synthetic history
- Touch-based navigation between pages

### What It Does Not Simulate

- SD card I/O and storage persistence
- Real Wi-Fi, SNTP, or networking (the Wi-Fi panel runs against a mock radio)
- Embassy async runtime (uses a simple synchronous loop)
- Power management and sleep modes

---

## Getting Started

### Prerequisites

1. **Rust toolchain** (1.95+) with `xtensa` target support (ESP channel, Xtensa Rust 1.98.1.0: `espup install --toolchain-version 1.98.1.0`)
2. **probe-rs** to flash, run and read logs (`make run`); **espflash** also
   flashes, but shows no logs
3. **SDL2** for the desktop simulator (`brew install sdl2`)
4. A **Waveshare ESP32-S3-Touch-AMOLED-1.43** (for firmware deployment)
5. MicroSD card (16GB recommended, FAT32 formatted)

### Building

```bash
# Clone the repository
git clone https://github.com/trevorflahardy/baro-rs.git
cd baro-rs

# --- Firmware (ESP32-S3) ---
make fw-check          # Type-check firmware
make fw                # Build firmware (debug)
make fw-release        # Build firmware (release, LTO)
make fw-release-check  # Build it and check it holds no debug mailbox, benchmark or profiler
make fw-bench          # Release build with the debug mailbox and render profiler, for measuring
make fw-clippy         # Lint firmware

# --- Simulator (desktop) ---
make sim-check         # Type-check simulator
make sim               # Run the desktop simulator
make sim-clippy        # Lint simulator
make test              # Host unit tests (core + simulator + scripts)
make sim-shots-baseline  # Render the regression screenshots before a change...
make sim-shots-compare   # ...and fail if any differs after it

# --- Both ---
make check-all         # Type-check everything
make clippy-all        # Lint everything
make fmt               # Format all code
make fmt-check         # Check formatting (CI)

# --- Flash and run on the device (USB-C, no external probe) ---
make run               # Debug build, logs in the terminal and in .logs/
make run-release       # Release build
```

Logs go out over RTT through the board's built-in USB JTAG, so they show up
under `make run` (probe-rs) and not in a serial monitor.

The firmware has no Wi-Fi network built in. Pick one on the device under
Settings, Wi-Fi; it is saved in `config.bin` on the SD card and joined again
at every boot.

Without `make`, use the underlying Cargo commands directly:

```bash
# Firmware
cargo build --target xtensa-esp32s3-none-elf -Z build-std=alloc,core
cargo clippy --target xtensa-esp32s3-none-elf -Z build-std=alloc,core -- -D warnings

# Simulator
cargo run -p baro-simulator
cargo clippy -p baro-simulator -- -D warnings
```

### Sensor wiring check

Every boot logs an I²C bus scan before the sensors are first read: one line
per address that answered (`0x44 SHT40`, or `unknown device`), a summary, and
a warning for each expected device that did not answer. Expected devices follow
the enabled sensor features plus the board's own touch controller, IMU and RTC.
The same list is on the device under Settings → Diagnostics → I2C bus.

A sensor that is wired in later starts reading within ten seconds, without a
reboot; the scan itself runs only at boot. An `unknown device` at 0x77 or 0x5C
is a BMP388 or BH1750 whose address pin is not grounded.

### Looking at a running device

With the board on USB, a debug build (`make run`) can be watched and driven
from the host. Only one of these can use the probe at a time, so stop
`make run` first.

```bash
make attach                               # Follow the log without flashing or resetting
make device-shot                          # Save the screen to target/device-shots/device.png
make device-goto PAGE=diagnostics         # home, settings, display, diagnostics, pattern,
                                          # wifi, dial-<sensor>, trend-<sensor>
make device-tap X=233 Y=90                # Tap, through the firmware's own touch handling
make device-swipe X1=340 Y1=233 X2=120 Y2=233
make device-panic                         # Panic and reboot on purpose, to check panic handling
make device-bench FRAMES=16               # Time the stages of redrawing the page on screen
make device-bench-pages LABEL=before      # Time several pages (PAGES=...), save target/device-bench/before.json
make device-bench-compare BEFORE=before AFTER=after  # Two saved runs side by side, with ratios
make device-last-frame                    # Draw and flush time of the last frame drawn
make device-ls                            # List the files on the SD card
make device-pull FILE=roll_5m.bin         # Copy a file off the SD card into target/device-files/
make device-history                       # Print the newest stored 5-minute readings
```

The screenshot is the frame the firmware last sent to the panel, not a photo
of the glass. Navigation and touches need the `debug-mailbox` feature, which
debug builds have and release builds leave out.

To measure drawing at release speed, build `make fw-bench` (release, plus the
mailbox and a per-section cycle profile of every frame) and flash it with
`make device-flash FW_PROFILE=fw-bench`, which waits until the firmware
answers. Then pass `FW_PROFILE=fw-bench` to the `device-*` targets; the bench
reports also show where the cycles went, per section of drawing.

### Voice wiring (Waveshare board)

The voice is a MAX98357A I²S amplifier breakout with a small 8 Ω speaker on
the board's GPIO header. The main board in `hardware/` carries the same
amplifier on the same GPIOs.

| Breakout pin | Connect to        | Notes                                              |
|--------------|-------------------|----------------------------------------------------|
| BCLK         | GPIO16            | I²S bit clock                                      |
| LRC          | GPIO17            | I²S word select                                    |
| DIN          | GPIO18            | I²S data                                           |
| SD           | GPIO6             | Driven low between sounds to shut the amplifier down |
| Vin          | 3V3 (recommended) | The MAX98357A runs from 2.5 V to 5.5 V             |
| GND          | GND               |                                                    |
| + / −        | Speaker           | 8 Ω speaker across the two output terminals        |

Power the breakout from **3V3**. It is inside the datasheet's 2.5–5.5 V supply
range, it stays up on battery (a USB 5 V pin is only live while plugged in), and
it keeps the amplifier's supply at or above the 3.3 V that drives SD, which the
datasheet asks for when SD is driven straight from a logic pin. 5 V gives more
headroom but only while on USB. Leave the breakout's GAIN pin unconnected
(9 dB).

The firmware sends the same mono sample in both I²S slots, so the sound is
identical whichever channel the SD level selects. `PLAY_BOOT_CHIME` in
`crates/baro-firmware/src/bin/main.rs` plays a short chime after boot to check
the wiring; it is a bring-up aid and will be turned off.

---

## Documentation

- **[AGENTS.md](AGENTS.md)** — Code philosophy, style guide, and contribution requirements
- **[STORAGE.md](STORAGE.md)** — Detailed storage architecture and data lifecycle
- **[RELEASING.md](RELEASING.md)** — Versioning and how firmware and hardware releases are cut
- **Simulator** — `make sim` to run; see the [Desktop Simulator](#desktop-simulator) section above
- **Module docs** — Run `cargo doc --open -p baro-core` for inline documentation

---

## Contributing

We welcome contributions that align with the project's philosophy:

### Before Contributing
1. Read [AGENTS.md](AGENTS.md) thoroughly
2. Ensure your code passes:
   - `make fmt-check`
   - `make clippy-all`
   - `make test`
3. Test on hardware when modifying HAL or peripheral code

### What We're Looking For
- New sensor drivers (with type-safe integration)
- UI improvements and new visualizations
- Storage optimizations
- Documentation improvements
- Bug fixes and error handling improvements

### Contribution Standards
- **Clarity over cleverness** — readable code wins
- **No magic numbers** — use named constants with units
- **Robust error handling** — anticipate failures
- **Modular design** — keep functions small and focused
- **Test your changes** — verify on hardware when applicable

---

## Testing

```bash
# Lint everything (warnings = errors)
make clippy-all

# Format all code
make fmt

# Type-check firmware + simulator
make check-all

# Run the simulator for visual/interactive testing
make sim
```

---

## Performance Characteristics

- **Boot time**: ~2-3 seconds to first sensor reading
- **Sampling rate**: 10 seconds (configurable)
- **Display refresh**: 200ms (5 Hz)
- **SD write frequency**: ~1 minute (batched for wear leveling)
- **Memory usage**: ~80KB heap, extensive PSRAM utilization
- **Power consumption**: TBD (active development)

---

## License

Baro is free to build, use, study and modify for yourself. It is not free to
sell.

- **Firmware and software**: [PolyForm Noncommercial 1.0.0](LICENSE)
- **Hardware and enclosure designs**:
  [CC BY-NC-SA 4.0](hardware/LICENSE)

The interface is set in [Figtree](https://github.com/erikdkennedy/figtree),
used under the [SIL Open Font License 1.1](crates/baro-core/assets/fonts/OFL.txt).

Personal, hobby, educational and research use are all welcome. Selling
devices, kits, boards or enclosures made from these designs is not permitted,
and that holds for modified versions too. For anything commercial, get in
touch.

### Contribution

Contributions are accepted under the same licences. By contributing you also
allow the project owner to offer your contribution under other terms.

---

## Acknowledgments

Built with:
- [esp-hal](https://github.com/esp-rs/esp-hal) — ESP32 hardware abstraction
- [embassy](https://embassy.dev/) — Async runtime for embedded
- [embedded-graphics](https://github.com/embedded-graphics/embedded-graphics) — Display graphics
- [embedded-sdmmc](https://github.com/rust-embedded-community/embedded-sdmmc-rs) — SD card support

---

## Contact & Support

- **Issues**: [GitHub Issues](https://github.com/trevorflahardy/baro-rs/issues)
- **Discussions**: [GitHub Discussions](https://github.com/trevorflahardy/baro-rs/discussions)

---

**Built with care. Designed to last. Open to all.**
