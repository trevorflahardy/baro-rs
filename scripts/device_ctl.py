#!/usr/bin/env python3
"""Drive a running device through its debug probe: show a page, tap, swipe, read its SD card.

Looks up BARO_DEBUG_MAILBOX in the firmware ELF, writes a command into it
with probe-rs and waits for the firmware to report what it did with it. The
ELF must be the build that is running on the device, and that build must
have the `debug-mailbox` feature (`make fw` / `make run` / `make fw-bench`
turn it on).

`wait-ready` waits for a device that was just flashed or reset to answer;
`scripts/device_bench.py` drives the same functions over several pages.

The mailbox's words and codes are defined in
crates/baro-core/src/diagnostics/debug_command.rs; change both together.
"""

from __future__ import annotations

import argparse
import secrets
import sys
import time
from pathlib import Path

from device_probe import (
    BYTES_PER_WORD,
    ProbeError,
    probe_read,
    probe_read_words,
    probe_write_words,
    symbol_address,
)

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
COMMAND_LIST_FILES = 5
COMMAND_READ_FILE = 6
COMMAND_RENDER_BENCH = 7
COMMAND_LAST_FRAME = 8

# What the file commands answer in.
DATA_SYMBOL = b"BARO_DEBUG_DATA"
DATA_INFO_SYMBOL = b"BARO_DEBUG_DATA_INFO"
DATA_BYTES = 2048
DATA_INFO_WORDS = 2
FILE_NAME_BYTES = 12

# A benchmark draws at most this many frames.
MAX_BENCH_FRAMES = 32
DEFAULT_BENCH_FRAMES = 16
# Reading the mailbox halts the chip for a moment, which would land in the
# frames being timed. So the first look for a benchmark's answer waits this
# long per frame, more than a debug build takes to draw and send one.
BENCH_QUIET_SECS_PER_FRAME = 0.6

RESULT_DONE = 1
REJECTIONS = {
    2: "unknown command code",
    3: "unknown page code",
    4: "a coordinate is outside the panel (or under the bezel of a round one)",
    5: "the file name is empty or not plain text",
    6: "the device has no SD card",
    7: "the SD card could not be read, or has no file of that name",
    8: f"a benchmark draws 1 to {MAX_BENCH_FRAMES} frames",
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

# `wait-ready`: how long to wait for a booting device by default, how often
# to look, and how long a request may go unanswered before it is written
# again (one written while the firmware is still starting can be wiped when
# its RAM is set up).
DEFAULT_READY_TIMEOUT_SECS = 60.0
READY_POLL_INTERVAL_SECS = 0.5
READY_RETRY_SECS = 3.0
# How long `wait-ready` goes on waiting once the firmware answers. The first
# frame is drawn before any sensor has a reading (the SCD41 takes a little over
# 10 s), and a page without readings draws faster than the same page with them.
DEFAULT_READY_SETTLE_SECS = 15.0
# How the answer to last-frame starts once the display has drawn a frame.
FRAME_ANSWER_PREFIX = "draw "


def word(text: str) -> int:
    """A command-line number that fits a mailbox word."""
    value = int(text, 0)
    if not 0 <= value <= MAX_WORD:
        raise argparse.ArgumentTypeError(f"{text} does not fit an unsigned 32-bit word")
    return value


def file_name(text: str) -> str:
    if not text or len(text) > FILE_NAME_BYTES or not text.isascii() or not text.isprintable() or " " in text:
        raise argparse.ArgumentTypeError(
            f"a file name is 1 to {FILE_NAME_BYTES} plain characters without spaces (an 8.3 name)"
        )
    return text


def name_words(name: str) -> list[int]:
    """A file name as the three argument words the firmware unpacks."""
    padded = name.encode("ascii").ljust(FILE_NAME_BYTES, b"\0")
    return [
        int.from_bytes(padded[start : start + BYTES_PER_WORD], "little")
        for start in range(0, FILE_NAME_BYTES, BYTES_PER_WORD)
    ]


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

    ls = commands.add_parser("ls", help="list the files in the SD card's root directory")
    ls.set_defaults(run=list_files)

    pull = commands.add_parser("pull", help="copy a file off the SD card")
    pull.add_argument("name", type=file_name, help="name in the card's root directory, at most 8.3")
    pull.add_argument("out", type=Path, help="where to write it on this computer")
    pull.set_defaults(run=pull_file)

    bench = commands.add_parser("bench", help="time the stages of drawing the page on screen")
    bench.add_argument("frames", type=word, nargs="?", default=DEFAULT_BENCH_FRAMES)
    bench.set_defaults(run=render_bench)

    last_frame = commands.add_parser("last-frame", help="print the timing of the frame last drawn")
    last_frame.set_defaults(run=last_frame_timing)

    wait_ready = commands.add_parser(
        "wait-ready", help="wait until a device just flashed or reset answers and has drawn a frame"
    )
    wait_ready.add_argument("--timeout", type=float, default=DEFAULT_READY_TIMEOUT_SECS, metavar="SECS")
    wait_ready.add_argument(
        "--settle", type=float, default=DEFAULT_READY_SETTLE_SECS, metavar="SECS",
        help="seconds to wait after the firmware answers, for the first sensor readings",
    )
    wait_ready.set_defaults(run_unchecked=wait_ready_command)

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
            "feature, as release builds are. Flash a debug build (`make run`) or `make fw-bench` "
            "and use its ELF."
        )
    return address


def wait_for_ack(chip: str, address: int, request_id: int, quiet_secs: float = 0.0) -> int:
    """Result of the request, once the firmware reports it finished.

    The device is left alone for `quiet_secs` first.
    """
    first = address + WORD_COMMAND * BYTES_PER_WORD
    time.sleep(quiet_secs)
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


def checked_mailbox(chip: str, elf: Path) -> int:
    """Address of the mailbox, once the device is seen to run this ELF's build."""
    address = mailbox_address(elf)
    mailbox = probe_read_words(chip, address, MAILBOX_WORDS)
    if mailbox[WORD_MAGIC] != MAILBOX_MAGIC:
        raise SystemExit(
            f"no debug mailbox at {address:#x} on the device (found {mailbox[WORD_MAGIC]:#010x}): "
            f"it runs a different build than {elf}. Nothing was written."
        )
    return address


def fresh_request_id(last_ack_id: int) -> int:
    """A non-zero request id other than the one last acknowledged."""
    request_id = secrets.randbelow(MAX_WORD) + 1
    while request_id == last_ack_id:
        request_id = secrets.randbelow(MAX_WORD) + 1
    return request_id


def write_request(chip: str, address: int, request_id: int, command: int, args: list[int]) -> None:
    """Write a request in one go, lowest address first: the command word lands last."""
    if len(args) > ARG_WORDS:
        raise SystemExit(f"a command takes at most {ARG_WORDS} argument words")
    args = args + [0] * (ARG_WORDS - len(args))
    probe_write_words(chip, address + WORD_REQUEST_ID * BYTES_PER_WORD, [request_id, *args, command])


def send(chip: str, address: int, command: int, args: list[int], sent: str, quiet_secs: float = 0.0) -> None:
    """Have the firmware carry out one command; exit with its reason if it refuses.

    `quiet_secs` is how long the device is left alone before its answer is
    looked for.
    """
    mailbox = probe_read_words(chip, address, MAILBOX_WORDS)
    if mailbox[WORD_COMMAND] != COMMAND_NONE:
        raise SystemExit(
            f"command {mailbox[WORD_COMMAND]} is still waiting in the mailbox: the firmware is not "
            "taking commands. It may have hung; look at the log with `make attach`."
        )

    request_id = fresh_request_id(mailbox[WORD_ACK_ID])
    write_request(chip, address, request_id, command, args)

    result = wait_for_ack(chip, address, request_id, quiet_secs)
    if result != RESULT_DONE:
        reason = REJECTIONS.get(result, f"result code {result}")
        raise SystemExit(f"the device rejected `{sent}`: {reason}")


def data_symbol(elf: Path, name: bytes) -> int:
    address = symbol_address(elf, name)
    if address is None:
        raise SystemExit(f"{name.decode()} is not in {elf}: its build cannot read the SD card.")
    return address


def read_answer(chip: str, elf: Path) -> tuple[bytes, int]:
    """The valid bytes of the data buffer, and the length of the whole they are a piece of."""
    info = data_symbol(elf, DATA_INFO_SYMBOL)
    valid, total = probe_read_words(chip, info, DATA_INFO_WORDS)
    valid = min(valid, DATA_BYTES)
    words = -(-valid // BYTES_PER_WORD)
    data = probe_read(chip, data_symbol(elf, DATA_SYMBOL), words) if words else b""
    return data[:valid], total


def read_text_answer(chip: str, elf: Path) -> str:
    answer, _ = read_answer(chip, elf)
    return answer.decode("ascii", errors="replace")


def go_to(chip: str, address: int, page: str, settle_secs: float = DEFAULT_SETTLE_SECS) -> None:
    """Show `page` (a name in PAGES) and wait for its frame to be drawn."""
    send(chip, address, COMMAND_GO_TO, [page_code(page)], f"goto {page}")
    time.sleep(settle_secs)


def bench_report(chip: str, elf: Path, address: int, frames: int) -> str:
    """The firmware's report of drawing the page on screen `frames` times."""
    quiet_secs = frames * BENCH_QUIET_SECS_PER_FRAME
    send(chip, address, COMMAND_RENDER_BENCH, [frames], f"bench {frames}", quiet_secs)
    return read_text_answer(chip, elf)


def last_frame_report(chip: str, elf: Path, address: int) -> str:
    """The firmware's line about the frame it last drew."""
    send(chip, address, COMMAND_LAST_FRAME, [], "last-frame")
    return read_text_answer(chip, elf)


def list_files(arguments: argparse.Namespace, address: int) -> None:
    send(arguments.chip, address, COMMAND_LIST_FILES, [], "ls")
    sys.stdout.write(read_text_answer(arguments.chip, arguments.elf))


def pull_file(arguments: argparse.Namespace, address: int) -> None:
    contents = bytearray()
    while True:
        args = [*name_words(arguments.name), len(contents)]
        send(arguments.chip, address, COMMAND_READ_FILE, args, f"pull {arguments.name}")
        piece, total = read_answer(arguments.chip, arguments.elf)
        contents += piece
        if not piece or len(contents) >= total:
            break
    arguments.out.parent.mkdir(parents=True, exist_ok=True)
    arguments.out.write_bytes(contents)
    print(f"{arguments.out}: {len(contents)} bytes of {arguments.name}")


def render_bench(arguments: argparse.Namespace, address: int) -> None:
    sys.stdout.write(bench_report(arguments.chip, arguments.elf, address, arguments.frames))


def last_frame_timing(arguments: argparse.Namespace, address: int) -> None:
    sys.stdout.write(last_frame_report(arguments.chip, arguments.elf, address))


# A request `wait-ready` has written: its id and when it was written.
Pending = tuple[int, float]


def look_for_ready(chip: str, elf: Path, address: int, pending: Pending | None) -> tuple[str | None, Pending | None]:
    """One look at a booting device.

    Returns its last-frame answer once it has drawn a frame (else `None`),
    and the request now waiting for an answer. Raises ProbeError while the
    probe cannot reach the chip.
    """
    mailbox = probe_read_words(chip, address, MAILBOX_WORDS)
    if mailbox[WORD_MAGIC] != MAILBOX_MAGIC:
        return None, None
    if pending and mailbox[WORD_ACK_ID] == pending[0]:
        if mailbox[WORD_RESULT] == RESULT_DONE:
            answer = read_text_answer(chip, elf)
            if answer.startswith(FRAME_ANSWER_PREFIX):
                return answer, None
        # Answered before the first frame was drawn: ask again next time.
        return None, None
    unanswered_for = time.monotonic() - pending[1] if pending else READY_RETRY_SECS
    if mailbox[WORD_COMMAND] != COMMAND_NONE or unanswered_for < READY_RETRY_SECS:
        return None, pending
    request_id = fresh_request_id(mailbox[WORD_ACK_ID])
    write_request(chip, address, request_id, COMMAND_LAST_FRAME, [])
    return None, (request_id, time.monotonic())


def wait_until_ready(chip: str, elf: Path, timeout_secs: float) -> str:
    """Wait until the firmware takes commands and has drawn a frame; return
    its last-frame answer.

    The magic word alone proves nothing after a reset, since RAM still holds
    the previous run's, so the device must answer a request.
    """
    address = mailbox_address(elf)
    deadline = time.monotonic() + timeout_secs
    pending = None
    while time.monotonic() < deadline:
        try:
            answer, pending = look_for_ready(chip, elf, address, pending)
        except ProbeError:
            answer, pending = None, None
        if answer is not None:
            return answer
        time.sleep(READY_POLL_INTERVAL_SECS)
    raise SystemExit(
        f"the device did not answer within {timeout_secs:g} s. Is it running the build of {elf} "
        "(with the debug mailbox)? Look at the log with `make attach`."
    )


def wait_ready_command(arguments: argparse.Namespace) -> None:
    if symbol_address(arguments.elf, MAILBOX_SYMBOL) is None:
        # A release image cannot be asked anything, and nothing else in its
        # RAM tells this boot from the last one.
        print(f"{arguments.elf} has no debug mailbox (a release build): not waiting for it to answer")
        return
    started = time.monotonic()
    answer = wait_until_ready(arguments.chip, arguments.elf, arguments.timeout)
    print(f"answered after {time.monotonic() - started:.1f} s; last frame: {answer.strip()}")
    time.sleep(arguments.settle)
    print(f"ready: waited {arguments.settle:g} s more for the first sensor readings")


def main() -> None:
    arguments = parse_arguments()
    if hasattr(arguments, "run_unchecked"):
        arguments.run_unchecked(arguments)
        return
    address = checked_mailbox(arguments.chip, arguments.elf)
    if hasattr(arguments, "run"):
        arguments.run(arguments, address)
        return

    command, args = arguments.words(arguments)
    sent = " ".join(sys.argv[sys.argv.index(arguments.action) :])
    send(arguments.chip, address, command, args, sent)
    time.sleep(arguments.settle)
    print(f"done: {sent}")


if __name__ == "__main__":
    main()
