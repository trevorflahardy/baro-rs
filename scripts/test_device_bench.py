"""Host tests of the device scripts' pure parts: `make scripts-test`.

The report texts are the ones the Rust tests pin down
(`render_bench.rs`, `render_profile.rs`, `debug_mailbox.rs`), so a change
to the firmware's wording that breaks the parser fails here.
"""

import unittest

import device_bench
import sim_shots

# `RenderBenchReport`'s Display, as pinned in render_bench.rs.
BENCH_REPORT = (
    "frames      8\n"
    "clear       min 1 us median 2 us\n"
    "page draw   min 3 us median 4 us\n"
    "compare     min 5 us median 6 us\n"
    "send whole  min 7 us median 8 us\n"
)
# The start of `ProfileReport`'s Display, as pinned in render_profile.rs.
PROFILE_REPORT = (
    "profile per frame at 240 MHz (sections nest; a parent includes its children)\n"
    "clear              0 calls          0 cycles    0.000 ms\n"
    "disc               0 calls          0 cycles    0.000 ms\n"
    "arc                1 calls   11300000 cycles   47.083 ms\n"
    "arc-edge           1 calls    6600000 cycles   27.500 ms\n"
)
# `LastFrame`'s Display in debug_mailbox.rs.
LAST_FRAME = "draw 41000 us, flush 9000 us, sent 466x466\n"


class ParseBench(unittest.TestCase):
    def test_every_stage_line_is_read_in_order(self):
        report = device_bench.parse_bench(BENCH_REPORT)
        self.assertEqual(report["frames"], 8)
        self.assertEqual(list(report["stages"]), ["clear", "page draw", "compare", "send whole"])
        self.assertEqual(report["stages"]["send whole"], {"min_us": 7, "median_us": 8})
        self.assertEqual(report["sections"], {})

    def test_a_profile_is_read_into_sections(self):
        report = device_bench.parse_bench(BENCH_REPORT + PROFILE_REPORT)
        self.assertEqual(report["cpu_mhz"], 240)
        self.assertEqual(report["sections"]["arc"], {"calls": 1, "cycles": 11_300_000, "ms": 47.083})
        self.assertEqual(list(report["sections"]), ["clear", "disc", "arc", "arc-edge"])
        # Section lines are not mistaken for stages of the same name.
        self.assertEqual(report["stages"]["clear"], {"min_us": 1, "median_us": 2})

    def test_a_section_without_a_clock_rate_has_no_time(self):
        report = device_bench.parse_bench("text               3 calls        120 cycles    -- ms\n")
        self.assertEqual(report["sections"]["text"], {"calls": 3, "cycles": 120, "ms": None})


class ParseLastFrame(unittest.TestCase):
    def test_a_frame_is_read(self):
        self.assertEqual(
            device_bench.parse_last_frame(LAST_FRAME),
            {"draw_us": 41000, "flush_us": 9000, "sent": "466x466"},
        )

    def test_before_the_first_frame_there_is_none(self):
        self.assertIsNone(device_bench.parse_last_frame("no frame drawn yet\n"))


def run_of(label: str, scale: int) -> dict:
    page = device_bench.parse_bench(BENCH_REPORT + PROFILE_REPORT)
    page["stages"] = {
        stage: {"min_us": t["min_us"] * scale, "median_us": t["median_us"] * scale}
        for stage, t in page["stages"].items()
    }
    page["navigation"] = device_bench.parse_last_frame(LAST_FRAME)
    return {"label": label, "git": "abc1234", "profile": "fw-bench", "frames": 8, "pages": {"home": page}}


class Tables(unittest.TestCase):
    def test_the_stage_table_has_a_column_per_stage_and_the_navigation(self):
        table = device_bench.results_tables(run_of("now", 1000)).splitlines()
        self.assertEqual(
            table[0].split(),
            ["ms", "(median)", "clear", "page", "draw", "compare", "send", "whole", "nav", "draw", "nav", "flush"],
        )
        self.assertEqual(table[1].split(), ["home", "2.00", "4.00", "6.00", "8.00", "41.00", "9.00"])

    def test_columns_line_up(self):
        table = device_bench.format_table("page", {"home": {"a": "1.00"}, "dial-co2": {"a": "10.00"}})
        self.assertEqual(table.splitlines(), ["page          a", "home       1.00", "dial-co2  10.00"])

    def test_a_comparison_gives_before_after_and_ratio(self):
        text = device_bench.comparison(run_of("before", 2000), run_of("after", 1000))
        self.assertIn("4.00->2.00 0.50x", text)
        self.assertIn("11.30M->11.30M 1.00x", text)
        self.assertTrue(text.startswith("before: before (abc1234, fw-bench, 8 frames)"))


class SimShots(unittest.TestCase):
    def test_identical_shots_report_nothing(self):
        self.assertEqual(sim_shots.compare_set({"a.png": b"1"}, {"a.png": b"1"}), [])

    def test_changed_new_and_missing_shots_are_listed(self):
        problems = sim_shots.compare_set({"a.png": b"1", "b.png": b"2"}, {"a.png": b"9", "c.png": b"3"})
        self.assertEqual(problems, ["  differs: a.png", "  gone:    b.png", "  new:     c.png"])


if __name__ == "__main__":
    unittest.main()
