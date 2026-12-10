"""What the device scripts share: finding a symbol in the firmware ELF and
reading or writing the running device's memory with probe-rs.

Only one probe-rs process can hold the probe, so these fail while `make run`
or `make attach` is running.
"""

from __future__ import annotations

import struct
import subprocess
import tempfile
from collections.abc import Iterator
from pathlib import Path

BYTES_PER_WORD = 4

ELF_MAGIC = b"\x7fELF"
ELF32_HEADER = "<16sHHIIIIIHHHHHH"
ELF32_SECTION = "<IIIIIIIIII"
ELF32_SYMBOL = "<IIIBBH"
SECTION_TYPE_SYMTAB = 2


class ProbeError(SystemExit):
    """probe-rs failed. It exits like any other error unless caught, which
    a caller that waits for a booting device does."""


def elf_symbols(elf_path: Path) -> Iterator[tuple[bytes, int]]:
    """Name and address of every symbol in a 32-bit little-endian ELF."""
    if not elf_path.is_file():
        raise SystemExit(f"{elf_path} does not exist; build the firmware first")
    elf = elf_path.read_bytes()
    if elf[:4] != ELF_MAGIC:
        raise SystemExit(f"{elf_path} is not an ELF file")
    header = struct.unpack_from(ELF32_HEADER, elf)
    section_offset, section_size, section_count = header[6], header[11], header[12]
    sections = [
        struct.unpack_from(ELF32_SECTION, elf, section_offset + index * section_size)
        for index in range(section_count)
    ]
    for section in sections:
        if section[1] != SECTION_TYPE_SYMTAB:
            continue
        offset, size, strings_index, entry_size = section[4], section[5], section[6], section[9]
        strings_offset = sections[strings_index][4]
        for position in range(offset, offset + size, entry_size):
            name_offset, value, *_ = struct.unpack_from(ELF32_SYMBOL, elf, position)
            start = strings_offset + name_offset
            yield elf[start : elf.index(b"\0", start)], value


def symbol_address(elf_path: Path, name: bytes) -> int | None:
    """Address of `name` in a 32-bit little-endian ELF, or None without it."""
    return next((value for symbol, value in elf_symbols(elf_path) if symbol == name), None)


def probe_read(chip: str, address: int, words: int) -> bytes:
    """Read `words` 32-bit words from the device as little-endian bytes."""
    with tempfile.TemporaryDirectory() as scratch:
        dump = Path(scratch) / "dump.bin"
        command = [
            "probe-rs", "read", "--chip", chip, "--format", "binary",
            "--output", str(dump), "b32", hex(address), str(words),
        ]  # fmt: skip
        result = subprocess.run(command, capture_output=True, text=True)
        if result.returncode != 0:
            raise ProbeError(f"probe-rs read failed:\n{result.stderr.strip()}")
        return dump.read_bytes()


def probe_read_words(chip: str, address: int, words: int) -> tuple[int, ...]:
    """Read `words` 32-bit words from the device as integers."""
    return struct.unpack(f"<{words}I", probe_read(chip, address, words))


def probe_write_words(chip: str, address: int, values: list[int]) -> None:
    """Write 32-bit words to the device's RAM, lowest address first."""
    command = ["probe-rs", "write", "--chip", chip, "b32", hex(address)]
    command += [hex(value) for value in values]
    result = subprocess.run(command, capture_output=True, text=True)
    if result.returncode != 0:
        raise ProbeError(f"probe-rs write failed:\n{result.stderr.strip()}")
