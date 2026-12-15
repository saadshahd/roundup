"""Self-tests for macos_window_probe.py."""

from __future__ import annotations

import platform
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import macos_window_probe


class MacosWindowProbeTest(unittest.TestCase):
    def test_verify_surface_bounds_logical_and_retina(self) -> None:
        ok = macos_window_probe.verify_surface_bounds(
            pane_screen_rect=(240.0, 80.0, 960.0, 640.0),
            metal_layer_rect=(241.0, 80.0, 959.0, 640.0),
            tolerance_px=2.0,
        )
        self.assertTrue(ok["passed"])
        self.assertEqual(ok["max_abs_delta_px"], 1.0)

        retina_ok = macos_window_probe.verify_surface_bounds(
            pane_screen_rect=(240.0, 80.0, 960.0, 640.0),
            metal_layer_rect=(480.0, 160.0, 1920.0, 1280.0),
            dpr=2.0,
            metal_in_backing_pixels=True,
            tolerance_px=1.0,
        )
        self.assertTrue(retina_ok["passed"])
        self.assertEqual(retina_ok["max_abs_delta_px"], 0.0)

        misaligned = macos_window_probe.verify_surface_bounds(
            pane_screen_rect=(240.0, 80.0, 960.0, 640.0),
            metal_layer_rect=(255.0, 80.0, 960.0, 640.0),
            tolerance_px=2.0,
        )
        self.assertFalse(misaligned["passed"])
        self.assertEqual(misaligned["deltas_px"]["dx"], 15.0)

    def test_find_roundup_window_picks_largest_layer0(self) -> None:
        mock_windows = [
            {"window_id": 1, "owner": "Finder", "layer": 0, "bounds": {"x": 0, "y": 0, "w": 1200, "h": 800}},
            {"window_id": 2, "owner": "roundup", "layer": 25, "bounds": {"x": 0, "y": 0, "w": 1600, "h": 900}},
            {"window_id": 3, "owner": "roundup", "layer": 0, "bounds": {"x": 100, "y": 100, "w": 400, "h": 300}},
            {"window_id": 4, "owner": "Roundup", "layer": 0, "bounds": {"x": 50, "y": 50, "w": 1440, "h": 900}},
        ]
        win = macos_window_probe.find_roundup_window(windows=mock_windows)
        self.assertIsNotNone(win)
        assert win is not None
        self.assertEqual(win["window_id"], 4)

    def test_cua_recipe_covers_all_overlays(self) -> None:
        recipe = macos_window_probe.build_cua_recipe("roundup", Path("/tmp/gpu-verify"))
        self.assertEqual(recipe["requires_env"], "ROUNDUP_ALLOW_WINDOW=1")
        for overlay in ("Find", "WaitingCard", "PlayMarks", "Dialog", "Drawer"):
            self.assertIn(overlay, recipe["overlays"])

    @unittest.skipUnless(platform.system() == "Darwin", "macOS CoreGraphics only")
    def test_live_cg_window_list_readonly(self) -> None:
        windows = macos_window_probe.list_windows()
        self.assertIsInstance(windows, list)
        self.assertGreater(len(windows), 0)
        sample = windows[0]
        for key in ("window_id", "pid", "owner", "layer", "bounds"):
            self.assertIn(key, sample)


if __name__ == "__main__":
    unittest.main()
