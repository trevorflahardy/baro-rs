#!/usr/bin/env python3
"""Drive a running device through its debug probe: show a page, tap, swipe.

Looks up BARO_DEBUG_MAILBOX in the firmware ELF, writes a command into it
with probe-rs and waits for the firmware to report what it did with it. The
ELF must be the build that is running on the device, and that build must
have the `debug-mailbox` feature (`make fw` / `make run` turn it on).

The mailbox's words and codes are defined in
crates/baro-core/src/diagnostics/debug_command.rs; change both together.
"""

import argparse
import secrets
import sys
import time
from pathlib import Path

from device_probe import BYTES_PER_WORD, probe_read_words, probe_write_words, symbol_address

MAILBOX_SYMBOL = b"BARO_DEBUG_MAILBOX"
MAILBOX_MAGIC = 0x4241524F
MAILBOX_WORDS = 9
WORD_MAGIC = 0
WORD_REQUEST_ID = 1
WORD_COMMAND = 6
WORD_ACK_ID = 7
WORD_RESULT = 8
ARG_WORDS = 4
MAX_WORD = 0xFFFF_FFFF

COMMAND_NONE = 0
COMMAND_GO_TO = 1
COMMAND_TAP = 2
COMMAND_SWIPE = 3
COMMAND_PANIC = 4

RESULT_DONE = 1
REJECTIONS = {
    2: "unknown command code",
    3: "unknown page code",
    4: "a coordinate is outside the panel (or under the bezel of a round one)",
}

# Position of each sensor in `SensorType::ALL`.
SENSORS = ["temperature", "humidity", "co2", "lux", "pressure"]
PAGE_DIAL_BASE = 16
PAGE_TREND_BASE = 32
PAGES = {
    "home": 0,
    "settings": 1,
    "display": 2,
    "diagnostics": 3,
    "pattern": 4,
    "wifi": 5,
    **{f"dial-{sensor}": PAGE_DIAL_BASE + index for index, sensor in enumerate(SENSORS)},
    **{f"trend-{sensor}": PAGE_TREND_BASE + index for index, sensor in enumerate(SENSORS)},
}

# The firmware polls every 50 ms, but a gesture is only finished when the
# display manager has taken its release, and it may redraw the page (about
# half a second on a debug build) for every touch event before that.
ACK_TIMEOUT_SECS = 15.0
ACK_POLL_INTERVAL_SECS = 0.2
# A command is acknowledged when the display manager has taken it, not when
# the panel shows the result. Wait for that frame before returning, so a
# `make device-shot` that follows shows it.
DEFAULT_SETTLE_SECS = 1.0


def word(text: str) -> int:
    """A command-line number that fits a mailbox word."""
    value = int(text, 0)
    if not 0 <= value <= MAX_WORD:
        raise argparse.ArgumentTypeError(f"{text} does not fit an unsigned 32-bit word")
    return value


def page_code(name: str) -> int:
    if name not in PAGES:
        raise argparse.ArgumentTypeError(f"unknown page {name!r}; use one of: {', '.join(PAGES)}")
    return PAGES[name]


def parse_arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("elf", type=Path, help="firmware ELF running on the device")
    parser.add_argument("--chip", default="esp32s3")
    parser.add_argument(
        "--settle", type=float, default=DEFAULT_SETTLE_SECS, metavar="SECS",
        help="wait this long after the command is taken, so the panel shows the result",
    )  # fmt: skip
    commands = parser.add_subparsers(dest="action", required=True)

    goto = commands.add_parser("goto", help="show a page")
    goto.add_argument("page", type=page_code, help=", ".join(PAGES))
    goto.set_defaults(words=lambda a: (COMMAND_GO_TO, [a.page]))

    tap = commands.add_parser("tap", help="tap the panel")
    tap.add_argument("x", type=word)
    tap.add_argument("y", type=word)
    tap.set_defaults(words=lambda a: (COMMAND_TAP, [a.x, a.y]))

    swipe = commands.add_parser("swipe", help="swipe from one point to another")
    for name in ("x1", "y1", "x2", "y2"):
        swipe.add_argument(name, type=word)
    swipe.set_defaults(words=lambda a: (COMMAND_SWIPE, [a.x1, a.y1, a.x2, a.y2]))

    panic = commands.add_parser("panic", help="make the firmware panic, to test its panic handling")
    panic.set_defaults(words=lambda a: (COMMAND_PANIC, []))

    raw = commands.add_parser("raw", help="send a command code and argument words as they are")
    raw.add_argument("code", type=word)
    raw.add_argument("args", type=word, nargs="*")
    raw.set_defaults(words=lambda a: (a.code, a.args))

    return parser.parse_args()


def mailbox_address(elf: Path) -> int:
    address = symbol_address(elf, MAILBOX_SYMBOL)
    if address is None:
        raise SystemExit(
            f"{MAILBOX_SYMBOL.decode()} is not in {elf}: it was built without the debug-mailbox "
            "feature, as release builds are. Flash a debug build (`make run`) and use its ELF."
        )
    return address


def wait_for_ack(chip: str, address: int, request_id: int) -> int:
    """Result of the request, once the firmware reports it finished."""
    first = address + WORD_COMMAND * BYTES_PER_WORD
    deadline = time.monotonic() + ACK_TIMEOUT_SECS
    while True:
        command, ack_id, result = probe_read_words(chip, first, MAILBOX_WORDS - WORD_COMMAND)
        if ack_id == request_id:
            return result
        if time.monotonic() >= deadline:
            taken = command == COMMAND_NONE
            state = "took the command and has not finished it" if taken else "has not taken the command"
            raise SystemExit(
                f"no answer after {ACK_TIMEOUT_SECS:g} s: the firmware {state}. "
                "It may have hung or panicked; look at the log with `make attach`."
            )
        time.sleep(ACK_POLL_INTERVAL_SECS)


def main() -> None:
    arguments = parse_arguments()
    command, args = arguments.words(arguments)
    if len(args) > ARG_WORDS:
        raise SystemExit(f"a command takes at most {ARG_WORDS} argument words")
    args = args + [0] * (ARG_WORDS - len(args))

    address = mailbox_address(arguments.elf)
    mailbox = probe_read_words(arguments.chip, address, MAILBOX_WORDS)
    if mailbox[WORD_MAGIC] != MAILBOX_MAGIC:
        raise SystemExit(
            f"no debug mailbox at {address:#x} on the device (found {mailbox[WORD_MAGIC]:#010x}): "
            f"it runs a different build than {arguments.elf}. Nothing was written."
        )
    if mailbox[WORD_COMMAND] != COMMAND_NONE:
        raise SystemExit(
            f"command {mailbox[WORD_COMMAND]} is still waiting in the mailbox: the firmware is not "
            "taking commands. It may have hung; look at the log with `make attach`."
        )

    request_id = secrets.randbelow(MAX_WORD) + 1
    while request_id == mailbox[WORD_ACK_ID]:
        request_id = secrets.randbelow(MAX_WORD) + 1
    # One write, lowest address first: the command word lands last.
    probe_write_words(
        arguments.chip, address + WORD_REQUEST_ID * BYTES_PER_WORD, [request_id, *args, command]
    )

    result = wait_for_ack(arguments.chip, address, request_id)
    sent = " ".join(sys.argv[sys.argv.index(arguments.action) :])
    if result != RESULT_DONE:
        reason = REJECTIONS.get(result, f"result code {result}")
        raise SystemExit(f"the device rejected `{sent}`: {reason}")
    time.sleep(arguments.settle)
    print(f"done: {sent}")


if __name__ == "__main__":
    sys.exit(main())
