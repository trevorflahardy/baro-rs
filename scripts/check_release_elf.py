#!/usr/bin/env python3
"""Fail if a firmware ELF carries the debug mailbox, the render benchmark or the render profiler.

`make fw-release-check` runs it on the release image, which must carry none
of them. Symbols are read from the ELF's symbol table with the same reader
the device scripts use (scripts/device_probe.py), so no binutils are needed.
Code that LTO inlined has no symbol of its own, so the image's bytes are
also searched for log text only that code holds.

Run it on a `make fw-bench` ELF to see it fail.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from device_probe import elf_symbols

# Parts of symbol names (Rust symbols are mangled, so a path's last parts
# show up as plain text in them).
FORBIDDEN_SYMBOLS = [
    b"BARO_DEBUG_MAILBOX",
    b"BARO_DEBUG_DATA",
    b"BARO_RENDER_PROFILE",
    b"RENDER_BENCH_REPORT",
    b"render_profile",
    b"debug_mailbox",
]
# Text only the mailbox, the benchmark and the profiler log or print.
FORBIDDEN_TEXT = [
    b"Debug mailbox ready",
    b"Render benchmark:",
    b"profile per frame at",
]


def findings(elf: Path) -> list[str]:
    """One line per forbidden symbol or text found in `elf`."""
    found = [
        f"symbol {name.decode(errors='replace')}"
        for name, _ in elf_symbols(elf)
        if any(part in name for part in FORBIDDEN_SYMBOLS)
    ]
    image = elf.read_bytes()
    found += [f"text {text.decode()!r}" for text in FORBIDDEN_TEXT if text in image]
    return found


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("elf", type=Path)
    arguments = parser.parse_args()
    found = findings(arguments.elf)
    if found:
        print(f"{arguments.elf} carries debug tooling a release image must not:")
        for line in found:
            print(f"  {line}")
        sys.exit(1)
    print(f"{arguments.elf}: no debug mailbox, render benchmark or render profiler")


if __name__ == "__main__":
    main()
