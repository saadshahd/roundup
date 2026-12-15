"""Self-tests for image_diff.py."""

from __future__ import annotations

import struct
import sys
import tempfile
import unittest
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import image_diff


def _make_solid(w: int, h: int, rgba: tuple[int, int, int, int]) -> image_diff.Image:
    buf = bytearray(bytes(rgba) * (w * h))
    return image_diff.Image(w, h, buf)


def _fill_rect(
    img: image_diff.Image,
    rect: tuple[int, int, int, int],
    rgba: tuple[int, int, int, int],
) -> None:
    x0, y0, w, h = rect
    r, g, b, a = rgba
    for y in range(y0, y0 + h):
        row = y * img.width * 4
        for x in range(x0, x0 + w):
            off = row + x * 4
            img.rgba[off] = r
            img.rgba[off + 1] = g
            img.rgba[off + 2] = b
            img.rgba[off + 3] = a


class ImageDiffTest(unittest.TestCase):
    def test_png_roundtrip_and_filters(self) -> None:
        img = _make_solid(32, 24, (20, 24, 30, 255))
        _fill_rect(img, (4, 4, 12, 10), (200, 120, 40, 255))
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "test.png"
            image_diff.write_png(p, img)
            loaded = image_diff.read_png(p)
            self.assertEqual((loaded.width, loaded.height), (32, 24))
            self.assertEqual(loaded.rgba, img.rgba)

            # Also verify PNG with Sub (1), Up (2), Avg (3), Paeth (4) filters decodes cleanly
            w, h = 8, 5
            raw = bytearray()
            # Row 0: filter 0 (None)
            raw.append(0)
            raw.extend(bytes([10, 20, 30] * w))
            # Row 1: filter 1 (Sub), deltas of 0 after first pixel
            raw.append(1)
            raw.extend(bytes([10, 20, 30]) + bytes([0, 0, 0] * (w - 1)))
            # Row 2: filter 2 (Up), delta 5 on every channel
            raw.append(2)
            raw.extend(bytes([5, 5, 5] * w))
            # Row 3: filter 3 (Avg), all zeros
            raw.append(3)
            raw.extend(bytes([0, 0, 0] * w))
            # Row 4: filter 4 (Paeth), all zeros
            raw.append(4)
            raw.extend(bytes([0, 0, 0] * w))

            ihdr = struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)  # RGB 8-bit
            png_bytes = (
                image_diff.PNG_SIG
                + image_diff._png_chunk(b"IHDR", ihdr)
                + image_diff._png_chunk(b"IDAT", zlib.compress(bytes(raw)))
                + image_diff._png_chunk(b"IEND", b"")
            )
            p2 = Path(tmp) / "filtered.png"
            p2.write_bytes(png_bytes)
            dec = image_diff.read_png(p2)
            self.assertEqual(dec.pixel(0, 0), (10, 20, 30, 255))
            self.assertEqual(dec.pixel(7, 1), (10, 20, 30, 255))
            self.assertEqual(dec.pixel(3, 2), (15, 25, 35, 255))

    def test_region_stats_blank_vs_non_blank(self) -> None:
        blank = _make_solid(40, 40, (16, 18, 22, 255))
        s_blank = image_diff.region_stats(blank)
        self.assertTrue(s_blank["is_blank"])
        self.assertEqual(s_blank["non_blank_pixels"], 0)

        drawn = _make_solid(40, 40, (16, 18, 22, 255))
        _fill_rect(drawn, (10, 10, 20, 10), (80, 220, 140, 255))
        s_drawn = image_diff.region_stats(drawn)
        self.assertFalse(s_drawn["is_blank"])
        self.assertEqual(s_drawn["non_blank_pixels"], 200)
        cc = image_diff.check_expected_colors(drawn, [(80, 220, 140)], min_ratio=0.1)
        self.assertTrue(cc["passed"])

    def test_compare_images_pass_and_fail_with_diff_png(self) -> None:
        a = _make_solid(32, 32, (20, 22, 26, 255))
        _fill_rect(a, (4, 4, 8, 8), (240, 240, 240, 255))
        b = image_diff.Image(a.width, a.height, bytearray(a.rgba))

        same = image_diff.compare_images(a, b)
        self.assertTrue(same["identical"])
        self.assertEqual(same["changed_pixels"], 0)
        self.assertEqual(same["ssim"], 1.0)
        self.assertIsNone(same["psnr_db"])

        # Mutate a 16x16 block
        _fill_rect(b, (16, 16, 16, 16), (255, 60, 60, 255))
        with tempfile.TemporaryDirectory() as tmp:
            diff_path = Path(tmp) / "diff.png"
            diff = image_diff.compare_images(a, b, diff_out=diff_path)
            self.assertFalse(diff["identical"])
            self.assertEqual(diff["changed_pixels"], 256)
            self.assertLess(diff["ssim"], 0.9)
            self.assertIsNotNone(diff["psnr_db"])
            self.assertTrue(diff_path.exists())
            diff_img = image_diff.read_png(diff_path)
            self.assertEqual(diff_img.pixel(20, 20), (255, 32, 160, 255))

    def test_overlay_occlusion_pass_fail_and_outside_disturbance(self) -> None:
        base = _make_solid(100, 80, (18, 20, 26, 255))
        _fill_rect(base, (5, 10, 80, 4), (210, 215, 220, 255))  # simulated terminal text line
        overlay_rect = (40, 8, 50, 20)

        # Case 1: Overlay renders cleanly ABOVE GPU surface
        good = image_diff.Image(base.width, base.height, bytearray(base.rgba))
        _fill_rect(good, overlay_rect, (44, 52, 68, 255))
        _fill_rect(good, (44, 14, 30, 6), (100, 180, 255, 255))
        res_pass = image_diff.check_overlay_occlusion(
            base,
            good,
            overlay_rect=overlay_rect,
            overlay_name="Find",
            expected_colors=[(44, 52, 68)],
        )
        self.assertTrue(res_pass["passed"], res_pass["reasons"])
        self.assertGreater(res_pass["inside"]["changed_ratio"], 0.9)
        self.assertEqual(res_pass["outside_changed_pixels"], 0)

        # Case 2: Overlay is occluded behind CAMetalLayer (identical to base)
        occluded = image_diff.Image(base.width, base.height, bytearray(base.rgba))
        res_occ = image_diff.check_overlay_occlusion(
            base, occluded, overlay_rect=overlay_rect, overlay_name="WaitingCard"
        )
        self.assertFalse(res_occ["passed"])
        self.assertTrue(any("occluded" in r for r in res_occ["reasons"]))

        # Case 3: Overlay rendered, but outside terminal area was corrupted/blanked
        corrupted = image_diff.Image(good.width, good.height, bytearray(good.rgba))
        _fill_rect(corrupted, (0, 40, 100, 40), (255, 0, 255, 255))
        res_bad = image_diff.check_overlay_occlusion(
            base, corrupted, overlay_rect=overlay_rect, overlay_name="Dialog"
        )
        self.assertFalse(res_bad["passed"])
        self.assertTrue(any("outside region disturbed" in r for r in res_bad["reasons"]))


if __name__ == "__main__":
    unittest.main()
