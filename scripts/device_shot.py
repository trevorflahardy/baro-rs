#!/usr/bin/env python3
"""Screenshot a running device through its debug probe.

Looks up BARO_FRAME_DUMP in the firmware ELF, reads the frame's address and
size from the device with probe-rs, reads the pixels and writes a PNG. The
ELF must be the build that is running on the device.

The picture is the frame the firmware last sent to the panel, not a photo of
the glass: brightness and panel faults do not show.
"""

import argparse
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

FRAME_SYMBOL = b"BARO_FRAME_DUMP"
FRAME_DESCRIPTOR_WORDS = 3
BYTES_PER_PIXEL = 2
BYTES_PER_WORD = 4
MAX_SIDE_PX = 2048

ELF_MAGIC = b"\x7fELF"
ELF32_HEADER = "<16sHHIIIIIHHHHHH"
ELF32_SECTION = "<IIIIIIIIII"
ELF32_SYMBOL = "<IIIBBH"
SECTION_TYPE_SYMTAB = 2


def symbol_address(elf: bytes, name: bytes) -> int:
    """Address of `name` in a 32-bit little-endian ELF."""
    if elf[:4] != ELF_MAGIC:
        raise SystemExit("not an ELF file")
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
            if elf[start : elf.index(b"\0", start)] == name:
                return value
    raise SystemExit(f"{name.decode()} is not in this ELF; build the firmware first")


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
            raise SystemExit(f"probe-rs read failed:\n{result.stderr.strip()}")
        return dump.read_bytes()


def png_chunk(kind: bytes, payload: bytes) -> bytes:
    checksum = zlib.crc32(kind + payload)
    return struct.pack(">I", len(payload)) + kind + payload + struct.pack(">I", checksum)


def rgb565_to_png(pixels: bytes, width: int, height: int) -> bytes:
    """Encode native-endian RGB565 rows as an 8-bit RGB PNG."""
    rows = bytearray()
    for y in range(height):
        rows.append(0)  # filter type: none
        for (word,) in struct.iter_unpack("<H", pixels[y * width * 2 : (y + 1) * width * 2]):
            red, green, blue = word >> 11, (word >> 5) & 0x3F, word & 0x1F
            rows += bytes(((red * 255 + 15) // 31, (green * 255 + 31) // 63, (blue * 255 + 15) // 31))
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + png_chunk(b"IHDR", header)
        + png_chunk(b"IDAT", zlib.compress(bytes(rows)))
        + png_chunk(b"IEND", b"")
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("elf", type=Path, help="firmware ELF running on the device")
    parser.add_argument("output", type=Path, help="PNG to write")
    parser.add_argument("--chip", default="esp32s3")
    arguments = parser.parse_args()

    descriptor_address = symbol_address(arguments.elf.read_bytes(), FRAME_SYMBOL)
    descriptor = probe_read(arguments.chip, descriptor_address, FRAME_DESCRIPTOR_WORDS)
    address, width, height = struct.unpack("<III", descriptor)
    if address == 0 or not (0 < width <= MAX_SIDE_PX and 0 < height <= MAX_SIDE_PX):
        raise SystemExit(
            f"no frame published (address {address:#x}, {width}x{height}): "
            "the device is still booting, or runs a different build than this ELF"
        )

    pixel_bytes = width * height * BYTES_PER_PIXEL
    words = -(-pixel_bytes // BYTES_PER_WORD)
    pixels = probe_read(arguments.chip, address, words)[:pixel_bytes]

    arguments.output.parent.mkdir(parents=True, exist_ok=True)
    arguments.output.write_bytes(rgb565_to_png(pixels, width, height))
    print(f"{arguments.output}: {width}x{height} from {address:#x}")


if __name__ == "__main__":
    sys.exit(main())
