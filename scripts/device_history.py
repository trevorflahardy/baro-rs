#!/usr/bin/env python3
"""Print the readings stored in a file copied off the device's SD card.

Reads a rollup file (`roll_5m.bin`, `roll_1h.bin`, `roll_day.bin`) or the
raw sample file (`raw.bin`) as `make device-pull` saves it, and prints one
line per record: its time and every sensor's reading in display units.

Record layouts are `Rollup` and `RawSample` in
crates/baro-core/src/storage/rollup_storage.rs; sensor positions and scales
are in crates/baro-core/src/sensors/mod.rs. Change them together.
"""

import argparse
import struct
import sys
from datetime import datetime, timezone
from pathlib import Path

MAX_SENSORS = 20
ROLLUP_RECORD_BYTES = 256
RAW_RECORD_BYTES = 96
RAW_FILE_NAME = "raw.bin"

# `storage::MISSING_READING`: the sensor gave no reading.
MISSING_READING = -(2**31)
MISSING_TEXT = "--"

# A time earlier than this is seconds since boot, not a date
# (`diagnostics::EARLIEST_PLAUSIBLE_UNIX_SECS`).
EARLIEST_PLAUSIBLE_UNIX_SECS = 1_735_689_600

# (column title, index in the values array, stored steps per display unit, decimals)
SENSORS = [
    ("temp °C", 0, 1_000, 1),
    ("hum %", 1, 1_000, 1),
    ("CO2 ppm", 2, 1_000, 0),
    ("lux", 3, 1_000, 1),
    ("hPa", 4, 100_000, 1),
]

TIME_WIDTH = 20
COLUMN_WIDTH = 9


def clock(timestamp: int) -> str:
    if timestamp < EARLIEST_PLAUSIBLE_UNIX_SECS:
        return f"boot+{timestamp} s"
    return datetime.fromtimestamp(timestamp, timezone.utc).strftime("%Y-%m-%d %H:%M:%S")


def reading(stored: int, steps_per_unit: int, decimals: int) -> str:
    if stored == MISSING_READING:
        return MISSING_TEXT
    return f"{stored / steps_per_unit:.{decimals}f}"


def records(data: bytes, record_bytes: int):
    """Each record's timestamp and its first array of sensor values."""
    layout = struct.Struct(f"<I{MAX_SENSORS}i")
    for start in range(0, len(data) - record_bytes + 1, record_bytes):
        timestamp, *values = layout.unpack_from(data, start)
        yield timestamp, values


def main() -> None:
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    parser.add_argument("file", type=Path, help="a file saved by `make device-pull`")
    parser.add_argument("--raw", action="store_true", help=f"read raw samples (assumed for {RAW_FILE_NAME})")
    parser.add_argument("--last", type=int, metavar="N", help="print only the last N records")
    arguments = parser.parse_args()

    is_raw = arguments.raw or arguments.file.name.lower() == RAW_FILE_NAME
    record_bytes = RAW_RECORD_BYTES if is_raw else ROLLUP_RECORD_BYTES
    data = arguments.file.read_bytes()
    if len(data) % record_bytes:
        sys.exit(f"{arguments.file}: {len(data)} bytes is not a whole number of {record_bytes}-byte records")

    rows = list(records(data, record_bytes))
    kind = "raw samples" if is_raw else "rollups (averages)"
    print(f"{arguments.file}: {len(rows)} {kind}")
    if arguments.last is not None:
        rows = rows[-arguments.last :] if arguments.last > 0 else []

    print("time (UTC)".ljust(TIME_WIDTH) + "".join(title.rjust(COLUMN_WIDTH) for title, *_ in SENSORS))
    for timestamp, values in rows:
        cells = (reading(values[index], steps, decimals) for _, index, steps, decimals in SENSORS)
        print(clock(timestamp).ljust(TIME_WIDTH) + "".join(cell.rjust(COLUMN_WIDTH) for cell in cells))


if __name__ == "__main__":
    main()
