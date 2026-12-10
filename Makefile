# baro-rs — Firmware + Simulator build commands
#
# The workspace contains both an ESP32-S3 firmware crate and a desktop
# simulator. Each needs a different target and toolchain configuration,
# so these Make targets wrap the correct cargo invocations.

ESP_TARGET  := xtensa-esp32s3-none-elf
BUILD_STD   := -Z build-std=alloc,core

# Target board. `amoled-143` (the Waveshare ESP32-S3-Touch-AMOLED-1.43) is the
# only one; each further board adds a branch here and a cargo feature.
BOARD       ?= amoled-143
ifeq ($(BOARD),amoled-143)
FW_FEATURES := --features board-amoled-143
else
$(error Unknown BOARD "$(BOARD)"; use amoled-143)
endif
FW_ARGS     := --target $(ESP_TARGET) $(BUILD_STD) $(FW_FEATURES)
# Debug builds also carry the debug mailbox, which `make device-goto`,
# `device-tap` and `device-swipe` drive. Release builds never do.
FW_DEV_ARGS := $(FW_ARGS) --features debug-mailbox

# Simulated panel for `make sim` / `make sim-shots`: round-<N> or <W>x<H>.
PROFILE     ?= round-240
SHOTS_DIR   := target/sim-shots
# Extra simulator flags, e.g. SIM_ARGS="--missing co2 --intermittent temperature".
SIM_ARGS    ?=

# Directory where `make run` / `make run-release` / `make attach` tee their output.
LOG_DIR     := .logs

# Build that is running on the device, for `make attach` and the `device-*`
# targets: debug (what `make run` flashes) or release.
FW_PROFILE  ?= debug
FW_ELF      := target/$(ESP_TARGET)/$(FW_PROFILE)/baro-firmware
PROBE_CHIP  := esp32s3
DEVICE_SHOT ?= target/device-shots/device.png
# Where `make device-pull` puts files copied off the device's SD card.
DEVICE_FILES ?= target/device-files
# What `make device-history` reads and how many of its newest records it prints.
FILE        ?= roll_5m.bin
LAST        ?= 12
FRAMES      ?= 16
DEVICE_CTL  := python3 scripts/device_ctl.py --chip $(PROBE_CHIP) $(FW_ELF)

# ----------------------------------------------------------------------------
# Running on the actual ESP32-S3
# ----------------------------------------------------------------------------
.PHONY: run run-release attach device-shot device-goto device-tap device-swipe device-bench device-last-frame device-panic device-ls device-pull device-history

run: ## Runs the firmware on the ESP32-S3 (debug), teeing output to .logs/
	@mkdir -p $(LOG_DIR)
	bash -c 'set -o pipefail; cargo run $(FW_DEV_ARGS) 2>&1 | tee $(LOG_DIR)/firmware-$(shell date +%Y%m%d-%H%M%S).log'

run-release: ## Runs the firmware on the ESP32-S3, teeing output to .logs/
	@mkdir -p $(LOG_DIR)
	bash -c 'set -o pipefail; cargo run $(FW_ARGS) --release 2>&1 | tee $(LOG_DIR)/firmware-release-$(shell date +%Y%m%d-%H%M%S).log'

attach: ## Follows the log of the firmware already running, without flashing or resetting it
	@mkdir -p $(LOG_DIR)
	bash -c 'set -o pipefail; probe-rs attach --chip $(PROBE_CHIP) $(FW_ELF) 2>&1 | tee $(LOG_DIR)/attach-$(shell date +%Y%m%d-%H%M%S).log'

device-shot: ## Saves the frame the running device shows to DEVICE_SHOT (a PNG)
	python3 scripts/device_shot.py --chip $(PROBE_CHIP) $(FW_ELF) $(DEVICE_SHOT)

device-goto: ## Shows a page on the running device: PAGE=home|settings|display|diagnostics|pattern|wifi|dial-<sensor>|trend-<sensor>
	$(DEVICE_CTL) goto $(PAGE)

device-tap: ## Taps the running device's panel at X=<px> Y=<px>
	$(DEVICE_CTL) tap $(X) $(Y)

device-swipe: ## Swipes on the running device's panel from X1=<px> Y1=<px> to X2=<px> Y2=<px>
	$(DEVICE_CTL) swipe $(X1) $(Y1) $(X2) $(Y2)

device-bench: ## Times the stages of drawing the page the running device shows, over FRAMES frames
	$(DEVICE_CTL) bench $(FRAMES)

device-last-frame: ## Prints how long the frame the running device last drew took
	$(DEVICE_CTL) last-frame

device-panic: ## Makes the running device panic and reboot, to check its panic handling
	$(DEVICE_CTL) panic

device-ls: ## Lists the files on the running device's SD card
	$(DEVICE_CTL) ls

device-pull: ## Copies FILE=<name> off the running device's SD card into DEVICE_FILES/
	$(DEVICE_CTL) pull $(FILE) $(DEVICE_FILES)/$(FILE)

device-history: ## Copies FILE=<rollup or raw file> off the SD card and prints its last LAST records
	$(DEVICE_CTL) pull $(FILE) $(DEVICE_FILES)/$(FILE)
	python3 scripts/device_history.py --last $(LAST) $(DEVICE_FILES)/$(FILE)

# ---------------------------------------------------------------------------
# Firmware (ESP32-S3)
# ---------------------------------------------------------------------------
.PHONY: fw fw-check fw-release fw-clippy fw-check-boards fw-clippy-boards

fw:           ## Build firmware (debug, with the debug mailbox)
	cargo build $(FW_DEV_ARGS)

fw-check:     ## Type-check firmware, with and without the debug mailbox
	cargo check $(FW_DEV_ARGS)
	cargo check $(FW_ARGS)

fw-release:   ## Build firmware (release, LTO)
	cargo build $(FW_ARGS) --release

fw-clippy:    ## Lint firmware, with and without the debug mailbox
	cargo clippy $(FW_DEV_ARGS) -- -D warnings
	cargo clippy $(FW_ARGS) -- -D warnings

fw-check-boards:  ## Type-check firmware for every board
	$(MAKE) fw-check BOARD=amoled-143

fw-clippy-boards: ## Lint firmware for every board
	$(MAKE) fw-clippy BOARD=amoled-143

# ---------------------------------------------------------------------------
# Simulator (host / desktop)
# ---------------------------------------------------------------------------
.PHONY: sim sim-shots sim-check sim-clippy test

sim:          ## Run the desktop simulator (PROFILE=round-<N>|<W>x<H>, SIM_ARGS=...)
	cargo run -p baro-simulator -- --profile $(PROFILE) $(SIM_ARGS)

sim-shots:    ## Render every page of PROFILE to PNGs in target/sim-shots/ (SIM_ARGS=...)
	cargo run -p baro-simulator -- --profile $(PROFILE) --screenshots $(SHOTS_DIR) $(SIM_ARGS)

sim-check:    ## Type-check the simulator
	cargo check -p baro-simulator

sim-clippy:   ## Lint the simulator
	cargo clippy -p baro-simulator --all-targets -- -D warnings

test:         ## Run host unit tests (core + simulator)
	cargo test -p baro-core -p baro-simulator

# ---------------------------------------------------------------------------
# Both
# ---------------------------------------------------------------------------
.PHONY: check-all clippy-all fmt fmt-check

check-all: fw-check-boards sim-check   ## Type-check firmware (all boards) + simulator

clippy-all: fw-clippy-boards sim-clippy ## Lint everything

fmt:          ## Format all code
	cargo fmt --all

fmt-check:    ## Check formatting (CI)
	cargo fmt --all -- --check

# ---------------------------------------------------------------------------
# Hardware (tscircuit board-as-code, in hardware/)
# ---------------------------------------------------------------------------
HW_DIR := hardware

.PHONY: hw-install hw-check hw-build hw-export hw-drc hw-release-gate

hw-install:   ## Install pinned hardware toolchain
	cd $(HW_DIR) && bun install --frozen-lockfile

hw-check:     ## Type-check, DRC, route and strict-check the board
	cd $(HW_DIR) && bun run typecheck && bun run check

hw-build:     ## Build + autoroute the board
	cd $(HW_DIR) && bun run build

hw-export:    ## Export Gerbers, KiCad files, netlist and PCB image to hardware/out/
	cd $(HW_DIR) && bun run export

hw-drc:       ## Independent KiCad DRC on the exported board (needs kicad-cli, run hw-export first)
	cd $(HW_DIR) && bun run drc

hw-release-gate: ## Fail unless hardware/src/orderable.ts marks the board orderable (release workflow only)
	cd $(HW_DIR) && node scripts/release-gate.mjs

# ---------------------------------------------------------------------------
# Help
# ---------------------------------------------------------------------------
.PHONY: help
help:         ## Show this help
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | \
		awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-14s\033[0m %s\n", $$1, $$2}'

.DEFAULT_GOAL := help
