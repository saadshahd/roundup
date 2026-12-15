#!/usr/bin/env python3
"""Zero-dependency PNG pixel-region verifier, overlay occlusion checker, and SSIM/PSNR comparator.

Supports 8-bit & 16-bit non-interlaced PNGs (Grayscale, RGB, Indexed/Palette, Gray+Alpha, RGBA)
with all 5 PNG scanline filters. Produces structured JSON reports and optional visual diff PNGs.

Usage:
    python3 tools/gpu-terminal-verify/image_diff.py inspect shot.png --rect 0,0,800,600
    python3 tools/gpu-terminal-verify/image_diff.py diff golden.png actual.png --diff-out diff.png
    python3 tools/gpu-terminal-verify/image_diff.py occlusion base.png overlay.png --name Find --rect 500,40,320,44
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import zlib
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

PNG_SIG = b"\x89PNG\r\n\x1a\n"


@dataclass
class Image:
    """In-memory 8-bit RGBA image."""

    width: int
    height: int
    rgba: bytearray  # length == width * height * 4

    def crop(self, rect: tuple[int, int, int, int]) -> Image:
        x, y, w, h = rect
        if x < 0 or y < 0 or w <= 0 or h <= 0 or x + w > self.width or y + h > self.height:
            raise ValueError(
                f"crop rect {(x, y, w, h)} out of bounds for {self.width}x{self.height}"
            )
        out = bytearray(w * h * 4)
        src_stride = self.width * 4
        dst_stride = w * 4
        src = memoryview(self.rgba)
        dst = memoryview(out)
        for row in range(h):
            s_off = (y + row) * src_stride + x * 4
            d_off = row * dst_stride
            dst[d_off : d_off + dst_stride] = src[s_off : s_off + dst_stride]
        return Image(w, h, out)

    def pixel(self, x: int, y: int) -> tuple[int, int, int, int]:
        off = (y * self.width + x) * 4
        return (self.rgba[off], self.rgba[off + 1], self.rgba[off + 2], self.rgba[off + 3])


def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa = abs(p - a)
    pb = abs(p - b)
    pc = abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def _unfilter_scanlines(raw: bytes, width: int, height: int, bpp: int) -> bytearray:
    stride = width * bpp
    expected = height * (stride + 1)
    if len(raw) < expected:
        raise ValueError(f"truncated PNG IDAT payload: got {len(raw)}, expected {expected}")

    out = bytearray(height * stride)
    prev_off = -stride
    src_idx = 0
    for row in range(height):
        ftype = raw[src_idx]
        src_idx += 1
        row_off = row * stride
        if ftype == 0:
            out[row_off : row_off + stride] = raw[src_idx : src_idx + stride]
        elif ftype == 1:
            for i in range(stride):
                left = out[row_off + i - bpp] if i >= bpp else 0
                out[row_off + i] = (raw[src_idx + i] + left) & 0xFF
        elif ftype == 2:
            if row == 0:
                out[row_off : row_off + stride] = raw[src_idx : src_idx + stride]
            else:
                for i in range(stride):
                    out[row_off + i] = (raw[src_idx + i] + out[prev_off + i]) & 0xFF
        elif ftype == 3:
            for i in range(stride):
                left = out[row_off + i - bpp] if i >= bpp else 0
                up = out[prev_off + i] if row > 0 else 0
                out[row_off + i] = (raw[src_idx + i] + ((left + up) >> 1)) & 0xFF
        elif ftype == 4:
            for i in range(stride):
                left = out[row_off + i - bpp] if i >= bpp else 0
                up = out[prev_off + i] if row > 0 else 0
                up_left = out[prev_off + i - bpp] if (row > 0 and i >= bpp) else 0
                out[row_off + i] = (raw[src_idx + i] + _paeth(left, up, up_left)) & 0xFF
        else:
            raise ValueError(f"unsupported PNG filter type {ftype} at row {row}")
        src_idx += stride
        prev_off = row_off
    return out


def read_png(path: str | Path) -> Image:
    """Decode a non-interlaced PNG file into an 8-bit RGBA Image."""
    data = Path(path).read_bytes()
    if len(data) < 8 or data[:8] != PNG_SIG:
        raise ValueError(f"not a PNG file: {path}")

    pos = 8
    width = height = bit_depth = color_type = interlace = 0
    palette: bytes | None = None
    trns: bytes | None = None
    idat_chunks: list[bytes] = []

    while pos + 8 <= len(data):
        length, ctype = struct.unpack(">I4s", data[pos : pos + 8])
        pos += 8
        chunk = data[pos : pos + length]
        pos += length + 4  # skip CRC
        if ctype == b"IHDR":
            width, height, bit_depth, color_type, _comp, _filt, interlace = struct.unpack(
                ">IIBBBBB", chunk
            )
        elif ctype == b"PLTE":
            palette = chunk
        elif ctype == b"tRNS":
            trns = chunk
        elif ctype == b"IDAT":
            idat_chunks.append(chunk)
        elif ctype == b"IEND":
            break

    if interlace != 0:
        raise ValueError("interlaced (Adam7) PNGs are not supported")
    if bit_depth not in (8, 16):
        raise ValueError(f"unsupported PNG bit depth: {bit_depth}")

    channels_by_type = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}
    if color_type not in channels_by_type:
        raise ValueError(f"unsupported PNG color type: {color_type}")

    channels = channels_by_type[color_type]
    bytes_per_sample = bit_depth // 8
    bpp = channels * bytes_per_sample

    raw = zlib.decompress(b"".join(idat_chunks))
    pixels = _unfilter_scanlines(raw, width, height, bpp)
    total = width * height

    if color_type == 6 and bit_depth == 8:
        return Image(width, height, pixels)

    rgba = bytearray(total * 4)
    if color_type == 2 and bit_depth == 8:
        for i in range(total):
            s = i * 3
            d = i * 4
            rgba[d] = pixels[s]
            rgba[d + 1] = pixels[s + 1]
            rgba[d + 2] = pixels[s + 2]
            rgba[d + 3] = 255
    elif color_type == 0 and bit_depth == 8:
        for i in range(total):
            g = pixels[i]
            d = i * 4
            rgba[d] = rgba[d + 1] = rgba[d + 2] = g
            rgba[d + 3] = 255
    elif color_type == 4 and bit_depth == 8:
        for i in range(total):
            s = i * 2
            g = pixels[s]
            d = i * 4
            rgba[d] = rgba[d + 1] = rgba[d + 2] = g
            rgba[d + 3] = pixels[s + 1]
    elif color_type == 3:
        if palette is None:
            raise ValueError("indexed PNG missing PLTE chunk")
        for i in range(total):
            idx = pixels[i]
            p = idx * 3
            d = i * 4
            rgba[d] = palette[p]
            rgba[d + 1] = palette[p + 1]
            rgba[d + 2] = palette[p + 2]
            rgba[d + 3] = trns[idx] if (trns is not None and idx < len(trns)) else 255
    else:
        # 16-bit: take high byte (MSB) of each channel
        for i in range(total):
            s = i * bpp
            d = i * 4
            if color_type == 6:
                rgba[d] = pixels[s]
                rgba[d + 1] = pixels[s + 2]
                rgba[d + 2] = pixels[s + 4]
                rgba[d + 3] = pixels[s + 6]
            elif color_type == 2:
                rgba[d] = pixels[s]
                rgba[d + 1] = pixels[s + 2]
                rgba[d + 2] = pixels[s + 4]
                rgba[d + 3] = 255
            elif color_type == 0:
                g = pixels[s]
                rgba[d] = rgba[d + 1] = rgba[d + 2] = g
                rgba[d + 3] = 255
            elif color_type == 4:
                g = pixels[s]
                rgba[d] = rgba[d + 1] = rgba[d + 2] = g
                rgba[d + 3] = pixels[s + 2]

    return Image(width, height, rgba)


def _png_chunk(ctype: bytes, payload: bytes) -> bytes:
    crc = zlib.crc32(ctype + payload) & 0xFFFFFFFF
    return struct.pack(">I", len(payload)) + ctype + payload + struct.pack(">I", crc)


def write_png(path: str | Path, img: Image) -> None:
    """Write an 8-bit RGBA Image to a PNG file."""
    stride = img.width * 4
    raw = bytearray(img.height * (stride + 1))
    src = memoryview(img.rgba)
    dst = memoryview(raw)
    for row in range(img.height):
        d_off = row * (stride + 1)
        dst[d_off] = 0  # Filter None
        s_off = row * stride
        dst[d_off + 1 : d_off + 1 + stride] = src[s_off : s_off + stride]

    ihdr = struct.pack(">IIBBBBB", img.width, img.height, 8, 6, 0, 0, 0)
    compressed = zlib.compress(bytes(raw), level=6)
    out = PNG_SIG + _png_chunk(b"IHDR", ihdr) + _png_chunk(b"IDAT", compressed) + _png_chunk(b"IEND", b"")
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    Path(path).write_bytes(out)


def parse_hex_color(value: str) -> tuple[int, int, int]:
    """Parse '#RRGGBB' or 'RRGGBB' into (r, g, b)."""
    s = value.strip().lstrip("#")
    if len(s) != 6:
        raise ValueError(f"invalid hex color: {value!r}")
    return (int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16))


def parse_rect(value: str) -> tuple[int, int, int, int]:
    """Parse 'x,y,w,h' into a 4-tuple of ints."""
    parts = [int(p.strip()) for p in value.split(",")]
    if len(parts) != 4:
        raise ValueError(f"rect must be x,y,w,h: {value!r}")
    return (parts[0], parts[1], parts[2], parts[3])


def _rgb_hex(rgb: tuple[int, int, int]) -> str:
    return f"#{rgb[0]:02x}{rgb[1]:02x}{rgb[2]:02x}"


def region_stats(
    img: Image,
    rect: tuple[int, int, int, int] | None = None,
    bg_color: tuple[int, int, int] | None = None,
    blank_tolerance: int = 8,
    top_k: int = 5,
) -> dict:
    """Compute non-blank ratio, dominant colors, and RGB mean/std for an image or sub-rect."""
    sub = img.crop(rect) if rect is not None else img
    total = sub.width * sub.height
    buf = sub.rgba

    if bg_color is None:
        corners = [
            sub.pixel(0, 0)[:3],
            sub.pixel(sub.width - 1, 0)[:3],
            sub.pixel(0, sub.height - 1)[:3],
            sub.pixel(sub.width - 1, sub.height - 1)[:3],
        ]
        bg_color = Counter(corners).most_common(1)[0][0]

    bg_r, bg_g, bg_b = bg_color
    non_blank = 0
    sum_r = sum_g = sum_b = 0
    sum_r2 = sum_g2 = sum_b2 = 0
    buckets: Counter[tuple[int, int, int]] = Counter()

    for off in range(0, total * 4, 4):
        r, g, b = buf[off], buf[off + 1], buf[off + 2]
        sum_r += r
        sum_g += g
        sum_b += b
        sum_r2 += r * r
        sum_g2 += g * g
        sum_b2 += b * b
        if (
            abs(r - bg_r) > blank_tolerance
            or abs(g - bg_g) > blank_tolerance
            or abs(b - bg_b) > blank_tolerance
        ):
            non_blank += 1
        # Quantize to 16-level buckets (4 bits per channel) for dominant color clustering
        buckets[((r >> 4) << 4, (g >> 4) << 4, (b >> 4) << 4)] += 1

    mean_r = sum_r / total
    mean_g = sum_g / total
    mean_b = sum_b / total
    std_r = math.sqrt(max(0.0, sum_r2 / total - mean_r * mean_r))
    std_g = math.sqrt(max(0.0, sum_g2 / total - mean_g * mean_g))
    std_b = math.sqrt(max(0.0, sum_b2 / total - mean_b * mean_b))
    non_blank_ratio = non_blank / total

    dominant = [
        {"hex": _rgb_hex(rgb), "rgb": list(rgb), "ratio": round(count / total, 4)}
        for rgb, count in buckets.most_common(top_k)
    ]

    return {
        "width": sub.width,
        "height": sub.height,
        "total_pixels": total,
        "background_hex": _rgb_hex(bg_color),
        "non_blank_pixels": non_blank,
        "non_blank_ratio": round(non_blank_ratio, 6),
        "is_blank": non_blank_ratio < 0.001,
        "mean_rgb": [round(mean_r, 2), round(mean_g, 2), round(mean_b, 2)],
        "std_rgb": [round(std_r, 2), round(std_g, 2), round(std_b, 2)],
        "dominant_colors": dominant,
    }


def check_expected_colors(
    img: Image,
    expected_colors: list[tuple[int, int, int]],
    rect: tuple[int, int, int, int] | None = None,
    tolerance: int = 24,
    min_ratio: float = 0.005,
) -> dict:
    """Verify each expected RGB color appears in at least min_ratio of pixels within tolerance."""
    sub = img.crop(rect) if rect is not None else img
    total = sub.width * sub.height
    buf = sub.rgba
    counts = [0] * len(expected_colors)

    for off in range(0, total * 4, 4):
        r, g, b = buf[off], buf[off + 1], buf[off + 2]
        for idx, (er, eg, eb) in enumerate(expected_colors):
            if abs(r - er) <= tolerance and abs(g - eg) <= tolerance and abs(b - eb) <= tolerance:
                counts[idx] += 1

    checks = []
    all_passed = True
    for idx, rgb in enumerate(expected_colors):
        ratio = counts[idx] / total
        passed = ratio >= min_ratio
        if not passed:
            all_passed = False
        checks.append(
            {
                "expected_hex": _rgb_hex(rgb),
                "matched_pixels": counts[idx],
                "ratio": round(ratio, 6),
                "min_ratio": min_ratio,
                "passed": passed,
            }
        )
    return {"passed": all_passed, "checks": checks}


def _compute_ssim(a: Image, b: Image, block: int = 8) -> float:
    """Compute mean luminance SSIM over non-overlapping block x block windows."""
    w, h = a.width, a.height
    c1 = (0.01 * 255.0) ** 2
    c2 = (0.03 * 255.0) ** 2

    bw = min(block, w)
    bh = min(block, h)
    ab = a.rgba
    bb = b.rgba

    ssim_sum = 0.0
    blocks = 0
    for by in range(0, h - bh + 1, bh):
        for bx in range(0, w - bw + 1, bw):
            n = bw * bh
            sx = sy = sx2 = sy2 = sxy = 0.0
            for ry in range(by, by + bh):
                row_off = (ry * w + bx) * 4
                for rx in range(bw):
                    off = row_off + rx * 4
                    lx = 0.299 * ab[off] + 0.587 * ab[off + 1] + 0.114 * ab[off + 2]
                    ly = 0.299 * bb[off] + 0.587 * bb[off + 1] + 0.114 * bb[off + 2]
                    sx += lx
                    sy += ly
                    sx2 += lx * lx
                    sy2 += ly * ly
                    sxy += lx * ly
            mx = sx / n
            my = sy / n
            vx = max(0.0, sx2 / n - mx * mx)
            vy = max(0.0, sy2 / n - my * my)
            cov = sxy / n - mx * my
            num = (2.0 * mx * my + c1) * (2.0 * cov + c2)
            den = (mx * mx + my * my + c1) * (vx + vy + c2)
            ssim_sum += num / den if den > 0 else 1.0
            blocks += 1
    return ssim_sum / blocks if blocks > 0 else 1.0


def compare_images(
    golden: Image,
    actual: Image,
    rect: tuple[int, int, int, int] | None = None,
    diff_out: str | Path | None = None,
    channel_tolerance: int = 2,
) -> dict:
    """Compare two PNG images via SSIM, PSNR, and changed-pixel ratio; optionally write diff PNG."""
    a = golden.crop(rect) if rect is not None else golden
    b = actual.crop(rect) if rect is not None else actual
    if a.width != b.width or a.height != b.height:
        raise ValueError(
            f"image dimensions differ: golden={a.width}x{a.height}, actual={b.width}x{b.height}"
        )

    total = a.width * a.height
    ab = a.rgba
    bb = b.rgba
    changed = 0
    max_diff = 0
    sq_err = 0.0
    diff_buf = bytearray(total * 4) if diff_out is not None else None

    for off in range(0, total * 4, 4):
        dr = abs(ab[off] - bb[off])
        dg = abs(ab[off + 1] - bb[off + 1])
        db = abs(ab[off + 2] - bb[off + 2])
        dmax = max(dr, dg, db)
        if dmax > max_diff:
            max_diff = dmax
        sq_err += dr * dr + dg * dg + db * db
        is_changed = dmax > channel_tolerance
        if is_changed:
            changed += 1
        if diff_buf is not None:
            if is_changed:
                diff_buf[off] = 255
                diff_buf[off + 1] = 32
                diff_buf[off + 2] = 160
                diff_buf[off + 3] = 255
            else:
                gray = (ab[off] * 3 + ab[off + 1] * 6 + ab[off + 2]) // 30
                diff_buf[off] = gray
                diff_buf[off + 1] = gray
                diff_buf[off + 2] = gray
                diff_buf[off + 3] = 255

    mse = sq_err / (total * 3) if total > 0 else 0.0
    psnr = float("inf") if mse == 0.0 else 10.0 * math.log10((255.0 * 255.0) / mse)
    ssim = _compute_ssim(a, b)
    changed_ratio = changed / total if total > 0 else 0.0

    if diff_out is not None and diff_buf is not None:
        write_png(diff_out, Image(a.width, a.height, diff_buf))

    return {
        "width": a.width,
        "height": a.height,
        "total_pixels": total,
        "changed_pixels": changed,
        "changed_ratio": round(changed_ratio, 6),
        "max_channel_diff": max_diff,
        "psnr_db": None if math.isinf(psnr) else round(psnr, 3),
        "identical": mse == 0.0,
        "ssim": round(ssim, 6),
        "diff_out": str(diff_out) if diff_out is not None else None,
    }


def check_overlay_occlusion(
    base: Image,
    with_overlay: Image,
    overlay_rect: tuple[int, int, int, int],
    overlay_name: str,
    expected_colors: list[tuple[int, int, int]] | None = None,
    min_changed_ratio: float = 0.15,
    max_outside_changed_ratio: float = 0.05,
    channel_tolerance: int = 8,
    diff_out: str | Path | None = None,
) -> dict:
    """Prove a DOM overlay (Find, WaitingCard, PlayMarks, Dialog, Drawer) sits cleanly ABOVE the GPU surface.

    Fails if the overlay region is occluded (too few pixels changed vs base) or if the outside
    terminal surface was unexpectedly corrupted/blanked.
    """
    if base.width != with_overlay.width or base.height != with_overlay.height:
        raise ValueError(
            f"image dimensions differ: base={base.width}x{base.height}, overlay={with_overlay.width}x{with_overlay.height}"
        )

    inside = compare_images(
        base,
        with_overlay,
        rect=overlay_rect,
        diff_out=diff_out,
        channel_tolerance=channel_tolerance,
    )
    # Count changed pixels outside overlay_rect
    ox, oy, ow, oh = overlay_rect
    ox2, oy2 = ox + ow, oy + oh
    outside_total = base.width * base.height - ow * oh
    outside_changed = 0
    ab = base.rgba
    bb = with_overlay.rgba
    w = base.width
    for y in range(base.height):
        in_y = oy <= y < oy2
        row_off = y * w * 4
        for x in range(w):
            if in_y and ox <= x < ox2:
                continue
            off = row_off + x * 4
            if (
                abs(ab[off] - bb[off]) > channel_tolerance
                or abs(ab[off + 1] - bb[off + 1]) > channel_tolerance
                or abs(ab[off + 2] - bb[off + 2]) > channel_tolerance
            ):
                outside_changed += 1

    outside_ratio = (outside_changed / outside_total) if outside_total > 0 else 0.0
    color_report = (
        check_expected_colors(with_overlay, expected_colors, rect=overlay_rect)
        if expected_colors
        else None
    )

    reasons: list[str] = []
    if inside["changed_ratio"] < min_changed_ratio:
        reasons.append(
            f"overlay '{overlay_name}' appears occluded: inside changed_ratio={inside['changed_ratio']:.4f} < {min_changed_ratio:.4f}"
        )
    if outside_ratio > max_outside_changed_ratio:
        reasons.append(
            f"outside region disturbed: outside_changed_ratio={outside_ratio:.4f} > {max_outside_changed_ratio:.4f}"
        )
    if color_report is not None and not color_report["passed"]:
        reasons.append(f"overlay '{overlay_name}' missing expected color(s)")

    return {
        "overlay": overlay_name,
        "rect": list(overlay_rect),
        "passed": len(reasons) == 0,
        "reasons": reasons,
        "inside": inside,
        "outside_changed_pixels": outside_changed,
        "outside_total_pixels": outside_total,
        "outside_changed_ratio": round(outside_ratio, 6),
        "color_check": color_report,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="PNG pixel-region verifier, SSIM/PSNR diff, and overlay occlusion checker.")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_inspect = sub.add_parser("inspect", help="Inspect non-blank ratio and dominant colors of a PNG or rect.")
    p_inspect.add_argument("image", type=Path)
    p_inspect.add_argument("--rect", type=parse_rect, default=None, help="x,y,w,h")
    p_inspect.add_argument("--expect-color", action="append", default=[], help="Expected #RRGGBB color")
    p_inspect.add_argument("--min-non-blank", type=float, default=0.005)

    p_diff = sub.add_parser("diff", help="Compare golden vs actual PNG via SSIM, PSNR, and changed-pixel ratio.")
    p_diff.add_argument("golden", type=Path)
    p_diff.add_argument("actual", type=Path)
    p_diff.add_argument("--rect", type=parse_rect, default=None)
    p_diff.add_argument("--diff-out", type=Path, default=None)
    p_diff.add_argument("--min-ssim", type=float, default=0.98)
    p_diff.add_argument("--max-changed-ratio", type=float, default=0.01)
    p_diff.add_argument("--tolerance", type=int, default=2)

    p_occ = sub.add_parser("occlusion", help="Verify an overlay sits cleanly ABOVE the native GPU surface.")
    p_occ.add_argument("base", type=Path)
    p_occ.add_argument("overlay", type=Path)
    p_occ.add_argument("--name", required=True, help="Overlay name (Find, WaitingCard, PlayMarks, Dialog, Drawer)")
    p_occ.add_argument("--rect", required=True, type=parse_rect, help="x,y,w,h of overlay")
    p_occ.add_argument("--expect-color", action="append", default=[])
    p_occ.add_argument("--min-changed", type=float, default=0.15)
    p_occ.add_argument("--max-outside-changed", type=float, default=0.05)
    p_occ.add_argument("--diff-out", type=Path, default=None)

    args = parser.parse_args(argv)

    try:
        if args.cmd == "inspect":
            img = read_png(args.image)
            stats = region_stats(img, rect=args.rect)
            colors = (
                check_expected_colors(
                    img, [parse_hex_color(c) for c in args.expect_color], rect=args.rect
                )
                if args.expect_color
                else None
            )
            passed = (stats["non_blank_ratio"] >= args.min_non_blank) and (
                colors is None or colors["passed"]
            )
            out = {"passed": passed, "stats": stats, "color_check": colors}
            print(json.dumps(out, indent=2))
            return 0 if passed else 1

        if args.cmd == "diff":
            res = compare_images(
                read_png(args.golden),
                read_png(args.actual),
                rect=args.rect,
                diff_out=args.diff_out,
                channel_tolerance=args.tolerance,
            )
            passed = res["ssim"] >= args.min_ssim and res["changed_ratio"] <= args.max_changed_ratio
            res["passed"] = passed
            res["gates"] = {"min_ssim": args.min_ssim, "max_changed_ratio": args.max_changed_ratio}
            print(json.dumps(res, indent=2))
            return 0 if passed else 1

        if args.cmd == "occlusion":
            expected = [parse_hex_color(c) for c in args.expect_color] if args.expect_color else None
            res = check_overlay_occlusion(
                read_png(args.base),
                read_png(args.overlay),
                overlay_rect=args.rect,
                overlay_name=args.name,
                expected_colors=expected,
                min_changed_ratio=args.min_changed,
                max_outside_changed_ratio=args.max_outside_changed,
                diff_out=args.diff_out,
            )
            print(json.dumps(res, indent=2))
            return 0 if res["passed"] else 1
    except (OSError, ValueError) as exc:
        print(json.dumps({"error": str(exc)}), file=sys.stderr)
        return 2

    return 2


if __name__ == "__main__":
    raise SystemExit(main())
