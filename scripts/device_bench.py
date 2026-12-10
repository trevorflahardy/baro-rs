#!/usr/bin/env python3
"""Benchmark the drawing of several pages on a running device, save and compare the results.

`run` shows each page through the debug mailbox, reads how long that
navigation's frame took (last-frame), then has the firmware redraw the page
FRAMES times and time every stage (bench). It prints one table, page by
stage, and saves everything to target/device-bench/<label>.json with the git
revision, the build profile and the frame count. On a build with the
`render-profile` feature (`make fw-bench`) the bench report also says where
the cycles went, per section of rendering, and that is printed and saved
too.

`compare` prints two saved runs side by side: before -> after and the ratio
for every cell.

The firmware writes its reports as text (`RenderBenchReport`'s and
`ProfileReport`'s Display in baro-core); this script reads any stage or
section line it finds there, so the list of stages lives in Rust alone.
"""

from __future__ import annotations

import argparse
import datetime
import json
import re
import subprocess
import sys
from pathlib import Path

import device_ctl

BENCH_DIR = Path("target/device-bench")
DEFAULT_PAGES = ["home", "dial-co2", "trend-co2", "diagnostics", "settings"]
DEFAULT_FRAMES = 12

STAGE_LINE = re.compile(r"^(?P<stage>[a-z][a-z ]*?)\s+min (?P<min>\d+) us median (?P<median>\d+) us$")
FRAMES_LINE = re.compile(r"^frames\s+(?P<frames>\d+)$")
PROFILE_HEADER = re.compile(r"^profile per frame at (?P<mhz>\d+) MHz")
SECTION_LINE = re.compile(
    r"^(?P<section>\S+)\s+(?P<calls>\d+) calls\s+(?P<cycles>\d+) cycles\s+(?:(?P<ms>[\d.]+)|--) ms$"
)
LAST_FRAME_LINE = re.compile(r"^draw (?P<draw>\d+) us, flush (?P<flush>\d+) us, sent (?P<sent>\S+)$")

# Columns of the stage table for the navigation frame, from last-frame.
NAVIGATION_COLUMNS = {"nav draw": "draw_us", "nav flush": "flush_us"}
MICROS_PER_MILLI = 1000


def parse_bench(text: str) -> dict:
    """The stages (median and least time), frame count and section profile
    in the firmware's bench report."""
    report: dict = {"stages": {}, "sections": {}}
    for line in text.splitlines():
        line = line.strip()
        if match := FRAMES_LINE.match(line):
            report["frames"] = int(match["frames"])
        elif match := STAGE_LINE.match(line):
            report["stages"][match["stage"]] = {"min_us": int(match["min"]), "median_us": int(match["median"])}
        elif match := PROFILE_HEADER.match(line):
            report["cpu_mhz"] = int(match["mhz"])
        elif match := SECTION_LINE.match(line):
            report["sections"][match["section"]] = {
                "calls": int(match["calls"]),
                "cycles": int(match["cycles"]),
                "ms": float(match["ms"]) if match["ms"] else None,
            }
    return report


def parse_last_frame(text: str) -> dict | None:
    """The draw and flush time of the frame last drawn, or None before the first."""
    match = LAST_FRAME_LINE.match(text.strip())
    if not match:
        return None
    return {"draw_us": int(match["draw"]), "flush_us": int(match["flush"]), "sent": match["sent"]}


def stage_cells(page: dict) -> dict[str, int]:
    """Every timed cell of one page, in microseconds: the median of each
    stage and the navigation frame's draw and flush."""
    cells = {stage: timing["median_us"] for stage, timing in page["stages"].items()}
    navigation = page.get("navigation") or {}
    for column, key in NAVIGATION_COLUMNS.items():
        if key in navigation:
            cells[column] = navigation[key]
    return cells


def section_cells(page: dict) -> dict[str, int]:
    """Cycles per frame of each section of one page."""
    return {section: totals["cycles"] for section, totals in page.get("sections", {}).items()}


def columns_of(rows: dict[str, dict[str, int]]) -> list[str]:
    """Column names in the order they first appear."""
    columns: list[str] = []
    for cells in rows.values():
        columns += [column for column in cells if column not in columns]
    return columns


def format_table(title: str, rows: dict[str, dict[str, str]]) -> str:
    """An aligned table: one row per key of `rows`, one column per cell name."""
    columns = columns_of(rows)
    header = [title, *columns]
    lines = [[name, *(cells.get(column, "-") for column in columns)] for name, cells in rows.items()]
    widths = [max(len(row[index]) for row in [header, *lines]) for index in range(len(header))]

    def render(row: list[str]) -> str:
        first = row[0].ljust(widths[0])
        rest = [cell.rjust(width) for cell, width in zip(row[1:], widths[1:])]
        return "  ".join([first, *rest]).rstrip()

    return "\n".join([render(header), *(render(row) for row in lines)])


def micros_as_ms(micros: int) -> str:
    return f"{micros / MICROS_PER_MILLI:.2f}"


def results_tables(results: dict) -> str:
    """The stage table in milliseconds and, when profiled, the section table
    in milliseconds per frame (from the cycles and the CPU clock)."""
    pages = results["pages"]
    stages = {page: {c: micros_as_ms(v) for c, v in stage_cells(data).items()} for page, data in pages.items()}
    text = format_table("ms (median)", stages)
    sections = {}
    for page, data in pages.items():
        mhz = data.get("cpu_mhz")
        cells = section_cells(data)
        if cells and mhz:
            sections[page] = {section: micros_as_ms(cycles // mhz) for section, cycles in cells.items()}
    if sections:
        text += "\n\n" + format_table("ms per frame (profile)", sections)
    return text


def ratio_cell(before: int | None, after: int | None, unit) -> str:
    if before is None or after is None:
        return "-"
    ratio = f"{after / before:.2f}x" if before else "new"
    return f"{unit(before)}->{unit(after)} {ratio}"


def compare_rows(before: dict, after: dict, cells_of, unit) -> dict[str, dict[str, str]]:
    """Per page in both runs: before -> after and the ratio of every cell."""
    rows = {}
    for page in before["pages"]:
        if page not in after["pages"]:
            continue
        old, new = cells_of(before["pages"][page]), cells_of(after["pages"][page])
        names = list(old) + [name for name in new if name not in old]
        rows[page] = {name: ratio_cell(old.get(name), new.get(name), unit) for name in names}
    return rows


def describe(results: dict) -> str:
    return f"{results['label']} ({results['git']}, {results['profile']}, {results['frames']} frames)"


def comparison(before: dict, after: dict) -> str:
    lines = [f"before: {describe(before)}", f"after:  {describe(after)}", ""]
    lines.append(format_table("ms (median)", compare_rows(before, after, stage_cells, micros_as_ms)))
    sections = compare_rows(before, after, section_cells, lambda cycles: f"{cycles / 1e6:.2f}M")
    if any(sections.values()):
        lines += ["", format_table("cycles per frame", sections)]
    return "\n".join(lines)


def git_describe() -> str:
    result = subprocess.run(["git", "describe", "--always", "--dirty"], capture_output=True, text=True)
    return result.stdout.strip() or "unknown"


def benchmark_page(chip: str, elf: Path, address: int, page: str, frames: int) -> dict:
    print(f"{page}: showing it, then {frames} frames", flush=True)
    device_ctl.go_to(chip, address, page)
    navigation = parse_last_frame(device_ctl.last_frame_report(chip, elf, address))
    result = parse_bench(device_ctl.bench_report(chip, elf, address, frames))
    result["navigation"] = navigation
    return result


def run(arguments: argparse.Namespace) -> None:
    address = device_ctl.checked_mailbox(arguments.chip, arguments.elf)
    results = {
        "label": arguments.label,
        "git": git_describe(),
        "profile": arguments.profile,
        "elf": str(arguments.elf),
        "frames": arguments.frames,
        "taken": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
        "pages": {},
    }
    for page in arguments.pages:
        results["pages"][page] = benchmark_page(arguments.chip, arguments.elf, address, page, arguments.frames)
    print()
    print(results_tables(results))
    out = BENCH_DIR / f"{arguments.label}.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(results, indent=2) + "\n")
    print(f"\nsaved {out}")


def load(label: str) -> dict:
    path = BENCH_DIR / f"{label}.json"
    if not path.is_file():
        raise SystemExit(f"no saved run {path}; `make device-bench-pages LABEL={label}` makes one")
    return json.loads(path.read_text())


def frame_count(text: str) -> int:
    frames = int(text, 0)
    if not 1 <= frames <= device_ctl.MAX_BENCH_FRAMES:
        raise argparse.ArgumentTypeError(f"a benchmark draws 1 to {device_ctl.MAX_BENCH_FRAMES} frames")
    return frames


def page_name(text: str) -> str:
    """A page the mailbox can show; argparse reports an unknown one."""
    device_ctl.page_code(text)
    return text


def parse_arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    actions = parser.add_subparsers(dest="action", required=True)

    run_parser = actions.add_parser("run", help="benchmark pages on the device and save the results")
    run_parser.add_argument("elf", type=Path, help="firmware ELF running on the device")
    run_parser.add_argument("--chip", default="esp32s3")
    run_parser.add_argument("--label", required=True, help=f"saved as {BENCH_DIR}/<label>.json")
    run_parser.add_argument("--profile", default="unknown", help="build profile of the ELF, for the record")
    run_parser.add_argument("--frames", type=frame_count, default=DEFAULT_FRAMES)
    run_parser.add_argument("--pages", nargs="+", type=page_name, default=DEFAULT_PAGES, metavar="PAGE")
    run_parser.set_defaults(run=run)

    compare_parser = actions.add_parser("compare", help="print two saved runs side by side")
    compare_parser.add_argument("before")
    compare_parser.add_argument("after")
    compare_parser.set_defaults(run=lambda a: print(comparison(load(a.before), load(a.after))))

    show_parser = actions.add_parser("show", help="print the tables of a saved run")
    show_parser.add_argument("label")
    show_parser.set_defaults(run=lambda a: print(results_tables(load(a.label))))

    return parser.parse_args()


def main() -> None:
    arguments = parse_arguments()
    arguments.run(arguments)


if __name__ == "__main__":
    sys.exit(main())
