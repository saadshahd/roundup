"""Self-tests for bench_compare.py."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import bench_compare


class BenchCompareTest(unittest.TestCase):
    def test_load_webkit_term_bench_baseline_format(self) -> None:
        sample = {
            "webkitVersion": "27.2",
            "xtermWebgl": {
                "keystroke_total_ms": {"n": 400, "p50": 17, "p95": 18, "p99": 21},
                "tui_frame_ms": {"n": 27, "p50": 17, "p95": 18, "p99": 19},
            },
        }
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "results.json"
            p.write_text(json.dumps(sample), encoding="utf-8")
            base = bench_compare.load_baseline(p, engine="xtermWebgl")
            self.assertEqual(base["keystroke_idle_p95_ms"], 18.0)
            self.assertEqual(base["frame_time_120x40_p95_ms"], 18.0)
            self.assertEqual(base["rss_10x_filled_mib"], 184.0)

    def test_load_real_webkit_baseline_if_present(self) -> None:
        if not bench_compare.DEFAULT_BASELINE_PATH.exists():
            self.skipTest("webkit-term-bench baseline not present on this machine")
        base = bench_compare.load_baseline(bench_compare.DEFAULT_BASELINE_PATH)
        self.assertEqual(base["keystroke_idle_p95_ms"], 18.0)
        self.assertEqual(base["frame_time_120x40_p95_ms"], 18.0)
        self.assertEqual(base["rss_10x_filled_mib"], 184.0)

    def test_extract_perf_keystroke_reports(self) -> None:
        good = {
            "os": "macos",
            "runs": 3,
            "reports": [
                {"probe": "roundup-keystroke-probe", "n": 1000, "dropped": 0, "p50": 4, "p95": 6.5, "frame_ms": 8.3},
                {"probe": "roundup-keystroke-probe", "n": 1000, "dropped": 0, "p50": 4, "p95": 7.2, "frame_ms": 8.3},
                {"probe": "roundup-keystroke-probe", "n": 1000, "dropped": 0, "p50": 4, "p95": 6.9, "frame_ms": 8.3},
            ],
        }
        summary = bench_compare.extract_perf_keystroke_summary(good)
        self.assertEqual(summary["p95_ms"], 7.2)
        self.assertEqual(summary["dropped"], 0)
        self.assertFalse(summary["is_flood"])

        invalid = {"reports": [{"probe": "roundup-keystroke-probe", "error": "no key echoed"}]}
        with self.assertRaises(ValueError):
            bench_compare.extract_perf_keystroke_summary(invalid)

    def test_gates_pass_when_all_targets_met(self) -> None:
        baseline = {
            "keystroke_idle_p95_ms": 18.0,
            "frame_time_120x40_p95_ms": 18.0,
            "rss_10x_filled_mib": 184.0,
        }
        native = {
            "keystroke_idle_p95_ms": 6.5,
            "keystroke_idle_dropped": 0,
            "keystroke_flood_p95_ms": 9.2,
            "keystroke_flood_dropped": 0,
            "frame_time_120x40_p95_ms": 1.1,
            "rss_10x_filled_mib": 68.0,
            "resize_reflow_10k_ms": 2.4,
        }
        report = bench_compare.evaluate_gates(native, baseline, strict=True)
        self.assertTrue(report["passed"], report["failures"])
        self.assertEqual(report["failures"], [])
        self.assertEqual(report["missing"], [])
        self.assertGreater(report["gates"]["frame_time_120x40_p95_ms"]["speedup_vs_baseline"], 10.0)
        md = bench_compare.format_markdown(report)
        self.assertIn("| 120x40 GPU frame p95 |", md)

    def test_gates_fail_on_each_regression(self) -> None:
        base_pass = {
            "keystroke_idle_p95_ms": 6.0,
            "keystroke_idle_dropped": 0,
            "keystroke_flood_p95_ms": 8.0,
            "keystroke_flood_dropped": 0,
            "frame_time_120x40_p95_ms": 1.0,
            "rss_10x_filled_mib": 70.0,
            "resize_reflow_10k_ms": 2.0,
        }
        regressions = [
            ("keystroke_idle_p95_ms", 16.0),
            ("keystroke_idle_dropped", 1),
            ("keystroke_flood_p95_ms", 18.5),
            ("keystroke_flood_dropped", 2),
            ("frame_time_120x40_p95_ms", 2.0),
            ("rss_10x_filled_mib", 100.5),
            ("resize_reflow_10k_ms", 5.1),
        ]
        for key, bad_val in regressions:
            with self.subTest(regression=key):
                mutated = dict(base_pass)
                mutated[key] = bad_val
                report = bench_compare.evaluate_gates(mutated, {}, strict=True)
                self.assertFalse(report["passed"])
                self.assertEqual(report["gates"][key]["status"], "fail")

    def test_strict_mode_fails_on_missing_metric(self) -> None:
        report = bench_compare.evaluate_gates({"keystroke_idle_p95_ms": 5.0}, {}, strict=True)
        self.assertFalse(report["passed"])
        self.assertGreater(len(report["missing"]), 0)


if __name__ == "__main__":
    unittest.main()
