#!/usr/bin/env python3
"""Check that a change leaves the simulator's screenshots byte for byte the same.

`baseline` renders every page of a few panel profiles into BASELINE_DIR;
`compare` renders them again into CURRENT_DIR and compares every PNG with
its baseline. Run `baseline` on the commit before a change and `compare` on
the change: any shot that differs, is new or is gone is listed, and the exit
status is non-zero.

The simulator draws with the same baro-core code as the firmware, so a
rendering change shows up here without a device.
"""

from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
from pathlib import Path

BASELINE_DIR = Path("target/sim-shots-baseline")
CURRENT_DIR = Path("target/sim-shots-current")

# Each set of shots: its directory name and the simulator flags that render it.
SHOT_SETS = {
    "round-466": ["--profile", "round-466"],
    "320x240": ["--profile", "320x240"],
    "round-466-missing-co2": ["--profile", "round-466", "--missing", "co2"],
}


def render(out_dir: Path) -> None:
    """Render every set into its own subdirectory of `out_dir`, emptied first."""
    for name, flags in SHOT_SETS.items():
        set_dir = out_dir / name
        shutil.rmtree(set_dir, ignore_errors=True)
        set_dir.mkdir(parents=True)
        command = ["cargo", "run", "--quiet", "-p", "baro-simulator", "--", *flags]
        command += ["--screenshots", str(set_dir)]
        print(f"rendering {name}: {' '.join(flags)}", flush=True)
        subprocess.run(command, check=True, stdout=subprocess.DEVNULL)


def shots(set_dir: Path) -> dict[str, bytes]:
    return {path.name: path.read_bytes() for path in sorted(set_dir.glob("*.png"))}


def compare_set(baseline: dict[str, bytes], current: dict[str, bytes]) -> list[str]:
    """Lines naming every shot that differs, is new or is gone; empty when none."""
    problems = []
    for name in sorted(baseline.keys() | current.keys()):
        if name not in current:
            problems.append(f"  gone:    {name}")
        elif name not in baseline:
            problems.append(f"  new:     {name}")
        elif baseline[name] != current[name]:
            problems.append(f"  differs: {name}")
    return problems


def compare() -> int:
    if not BASELINE_DIR.is_dir():
        raise SystemExit(f"no baseline in {BASELINE_DIR}; run `make sim-shots-baseline` first")
    render(CURRENT_DIR)
    differing = 0
    for name in SHOT_SETS:
        baseline = shots(BASELINE_DIR / name)
        current = shots(CURRENT_DIR / name)
        problems = compare_set(baseline, current)
        print(f"{name}: {len(baseline | current)} shots, {len(problems)} differ")
        for line in problems:
            print(line)
        differing += len(problems)
    return 1 if differing else 0


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("action", choices=["baseline", "compare"])
    arguments = parser.parse_args()
    if arguments.action == "baseline":
        render(BASELINE_DIR)
        print(f"baseline in {BASELINE_DIR}")
        return
    sys.exit(compare())


if __name__ == "__main__":
    main()
