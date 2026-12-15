#!/usr/bin/env python3
"""Read-only macOS CoreGraphics/Quartz window probe, screencapture helper, and cua-driver recipe.

Uses ctypes against CoreGraphics + CoreFoundation + stdlib plistlib (zero external Python
packages required) to inspect on-screen windows via CGWindowListCopyWindowInfo, capture a
specific window via /usr/sbin/screencapture, verify CAMetalLayer/NSView bounds match
.pane-screen, and emit (or run, when explicitly authorized) a cua-driver verification recipe
for resize-drag and overlay z-order checks.

Usage:
    python3 tools/gpu-terminal-verify/macos_window_probe.py list --owner roundup
    python3 tools/gpu-terminal-verify/macos_window_probe.py capture --owner roundup --out /tmp/roundup.png
    python3 tools/gpu-terminal-verify/macos_window_probe.py check-bounds --pane 240,80,960,640 --metal 240,80,960,640 --dpr 2
    python3 tools/gpu-terminal-verify/macos_window_probe.py recipe --app roundup --out-dir /tmp/gpu-verify
"""

from __future__ import annotations

import argparse
import ctypes
import json
import plistlib
import platform
import subprocess
import sys
from pathlib import Path

K_CG_WINDOW_LIST_ON_SCREEN_ONLY = 1 << 0
K_CG_WINDOW_LIST_EXCLUDE_DESKTOP = 1 << 4
K_CG_NULL_WINDOW_ID = 0
K_CF_PLIST_XML_V1 = 100

DEFAULT_ROUNDUP_OWNERS = ("roundup", "Roundup", "desktop")
OVERLAYS_TO_VERIFY = ("Find", "WaitingCard", "PlayMarks", "Dialog", "Drawer")


def _load_macos_frameworks() -> tuple[ctypes.CDLL, ctypes.CDLL]:
    if platform.system() != "Darwin":
        raise RuntimeError(f"macos_window_probe requires macOS (Darwin), got {platform.system()}")
    cg = ctypes.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics")
    cf = ctypes.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")

    cg.CGWindowListCopyWindowInfo.argtypes = [ctypes.c_uint32, ctypes.c_uint32]
    cg.CGWindowListCopyWindowInfo.restype = ctypes.c_void_p

    cf.CFPropertyListCreateData.argtypes = [
        ctypes.c_void_p,
        ctypes.c_void_p,
        ctypes.c_long,
        ctypes.c_ulong,
        ctypes.c_void_p,
    ]
    cf.CFPropertyListCreateData.restype = ctypes.c_void_p
    cf.CFDataGetLength.argtypes = [ctypes.c_void_p]
    cf.CFDataGetLength.restype = ctypes.c_long
    cf.CFDataGetBytePtr.argtypes = [ctypes.c_void_p]
    cf.CFDataGetBytePtr.restype = ctypes.c_void_p
    cf.CFRelease.argtypes = [ctypes.c_void_p]
    return cg, cf


def list_windows(owner_filter: str | None = None) -> list[dict]:
    """Return on-screen macOS windows via CGWindowListCopyWindowInfo (read-only)."""
    cg, cf = _load_macos_frameworks()
    arr = cg.CGWindowListCopyWindowInfo(
        K_CG_WINDOW_LIST_ON_SCREEN_ONLY | K_CG_WINDOW_LIST_EXCLUDE_DESKTOP,
        K_CG_NULL_WINDOW_ID,
    )
    if not arr:
        return []
    try:
        data = cf.CFPropertyListCreateData(None, arr, K_CF_PLIST_XML_V1, 0, None)
        if not data:
            return []
        try:
            length = cf.CFDataGetLength(data)
            ptr = cf.CFDataGetBytePtr(data)
            raw = ctypes.string_at(ptr, length)
        finally:
            cf.CFRelease(data)
    finally:
        cf.CFRelease(arr)

    entries = plistlib.loads(raw)
    needle = owner_filter.lower() if owner_filter else None
    result: list[dict] = []
    for item in entries:
        owner = str(item.get("kCGWindowOwnerName", ""))
        if needle and needle not in owner.lower():
            continue
        bounds = item.get("kCGWindowBounds", {})
        result.append(
            {
                "window_id": int(item.get("kCGWindowNumber", 0)),
                "pid": int(item.get("kCGWindowOwnerPID", 0)),
                "owner": owner,
                "title": str(item.get("kCGWindowName", "")),
                "layer": int(item.get("kCGWindowLayer", 0)),
                "alpha": float(item.get("kCGWindowAlpha", 1.0)),
                "on_screen": bool(item.get("kCGWindowIsOnscreen", False)),
                "bounds": {
                    "x": float(bounds.get("X", 0.0)),
                    "y": float(bounds.get("Y", 0.0)),
                    "w": float(bounds.get("Width", 0.0)),
                    "h": float(bounds.get("Height", 0.0)),
                },
            }
        )
    return result


def find_roundup_window(
    owners: tuple[str, ...] = DEFAULT_ROUNDUP_OWNERS,
    windows: list[dict] | None = None,
) -> dict | None:
    """Find the primary on-screen roundup window (layer 0, largest area)."""
    pool = windows if windows is not None else list_windows()
    lowered = {o.lower() for o in owners}
    candidates = [
        w
        for w in pool
        if w.get("layer", 0) == 0
        and w.get("bounds", {}).get("w", 0) > 50
        and w.get("bounds", {}).get("h", 0) > 50
        and any(o in str(w.get("owner", "")).lower() for o in lowered)
    ]
    if not candidates:
        return None
    candidates.sort(key=lambda w: w["bounds"]["w"] * w["bounds"]["h"], reverse=True)
    return candidates[0]


def capture_window(window_id: int, out_path: Path, shadow: bool = False) -> dict:
    """Capture a single macOS window by CGWindowID using /usr/sbin/screencapture (read-only)."""
    if platform.system() != "Darwin":
        raise RuntimeError("screencapture is only available on macOS")
    out_path.parent.mkdir(parents=True, exist_ok=True)
    cmd = ["/usr/sbin/screencapture", "-x", "-l", str(window_id)]
    if not shadow:
        cmd.append("-o")
    cmd.append(str(out_path))
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0 or not out_path.exists():
        raise RuntimeError(
            f"screencapture failed (exit {proc.returncode}): {proc.stderr.strip()}"
        )
    return {
        "window_id": window_id,
        "path": str(out_path),
        "bytes": out_path.stat().st_size,
        "command": cmd,
    }


def parse_rect_f(value: str) -> tuple[float, float, float, float]:
    parts = [float(p.strip()) for p in value.split(",")]
    if len(parts) != 4:
        raise ValueError(f"rect must be x,y,w,h: {value!r}")
    return (parts[0], parts[1], parts[2], parts[3])


def verify_surface_bounds(
    pane_screen_rect: tuple[float, float, float, float],
    metal_layer_rect: tuple[float, float, float, float],
    dpr: float = 1.0,
    metal_in_backing_pixels: bool = False,
    tolerance_px: float = 2.0,
) -> dict:
    """Verify CAMetalLayer/NSView bounds match .pane-screen within tolerance_px (logical px)."""
    if dpr <= 0:
        raise ValueError(f"dpr must be positive, got {dpr}")
    px, py, pw, ph = pane_screen_rect
    mx, my, mw, mh = metal_layer_rect
    if metal_in_backing_pixels:
        mx, my, mw, mh = mx / dpr, my / dpr, mw / dpr, mh / dpr

    deltas = {
        "dx": round(mx - px, 3),
        "dy": round(my - py, 3),
        "dw": round(mw - pw, 3),
        "dh": round(mh - ph, 3),
    }
    max_abs_delta = max(abs(v) for v in deltas.values())
    passed = max_abs_delta <= tolerance_px
    return {
        "passed": passed,
        "tolerance_px": tolerance_px,
        "dpr": dpr,
        "metal_in_backing_pixels": metal_in_backing_pixels,
        "pane_screen": {"x": px, "y": py, "w": pw, "h": ph},
        "metal_layer_logical": {"x": mx, "y": my, "w": mw, "h": mh},
        "deltas_px": deltas,
        "max_abs_delta_px": round(max_abs_delta, 3),
    }


def build_cua_recipe(app_name: str = "roundup", out_dir: Path = Path("/tmp/gpu-verify")) -> dict:
    """Build the structured cua-driver + image_diff verification recipe for Wave 2/3 integration."""
    out = str(out_dir)
    steps = [
        {
            "id": "snapshot-tree",
            "description": "Snapshot the roundup accessibility tree and locate .pane-screen / window bounds",
            "command": ["cua-driver", "snapshot", "--app", app_name, "--json"],
        },
        {
            "id": "probe-window",
            "description": "Query CGWindowListCopyWindowInfo for the running roundup window",
            "command": [
                "python3",
                "tools/gpu-terminal-verify/macos_window_probe.py",
                "list",
                "--owner",
                app_name,
            ],
        },
        {
            "id": "capture-base",
            "description": "Capture baseline screenshot of the native GPU terminal before overlays",
            "command": [
                "python3",
                "tools/gpu-terminal-verify/macos_window_probe.py",
                "capture",
                "--owner",
                app_name,
                "--out",
                f"{out}/base.png",
            ],
        },
        {
            "id": "overlay-find-open",
            "description": "Open Find overlay (Cmd+F) via cua-driver, capture, and run occlusion check",
            "command": ["cua-driver", "hotkey", "--app", app_name, "cmd+f"],
            "verify_command": [
                "python3",
                "tools/gpu-terminal-verify/image_diff.py",
                "occlusion",
                f"{out}/base.png",
                f"{out}/overlay-find.png",
                "--name",
                "Find",
                "--rect",
                "<find_x,find_y,find_w,find_h>",
                "--diff-out",
                f"{out}/diff-find.png",
            ],
        },
        {
            "id": "overlay-zorder-matrix",
            "description": "Repeat base vs overlay capture + occlusion check for all overlays",
            "overlays": list(OVERLAYS_TO_VERIFY),
        },
        {
            "id": "resize-drag-check",
            "description": "Resize window (+120px width, -120px width), re-query bounds, verify CAMetalLayer matches .pane-screen",
            "commands": [
                ["cua-driver", "window", "resize", "--app", app_name, "--delta-width", "120", "--delta-height", "0"],
                ["python3", "tools/gpu-terminal-verify/macos_window_probe.py", "capture", "--owner", app_name, "--out", f"{out}/after-resize-grow.png"],
                ["cua-driver", "window", "resize", "--app", app_name, "--delta-width", "-120", "--delta-height", "0"],
                ["python3", "tools/gpu-terminal-verify/macos_window_probe.py", "capture", "--owner", app_name, "--out", f"{out}/after-resize-restore.png"],
            ],
        },
    ]
    return {
        "app": app_name,
        "out_dir": out,
        "requires_env": "ROUNDUP_ALLOW_WINDOW=1",
        "overlays": list(OVERLAYS_TO_VERIFY),
        "steps": steps,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="macOS CoreGraphics window probe, screencapture, and cua-driver recipe.")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_list = sub.add_parser("list", help="List on-screen windows via CGWindowListCopyWindowInfo (read-only).")
    p_list.add_argument("--owner", default=None, help="Case-insensitive owner substring filter")

    p_cap = sub.add_parser("capture", help="Capture a window by ID or owner name via screencapture (read-only).")
    p_cap.add_argument("--window-id", type=int, default=None)
    p_cap.add_argument("--owner", default="roundup")
    p_cap.add_argument("--out", type=Path, required=True)
    p_cap.add_argument("--shadow", action="store_true")

    p_bounds = sub.add_parser("check-bounds", help="Verify CAMetalLayer/NSView bounds match .pane-screen.")
    p_bounds.add_argument("--pane", required=True, type=parse_rect_f, help="x,y,w,h of .pane-screen (logical px)")
    p_bounds.add_argument("--metal", required=True, type=parse_rect_f, help="x,y,w,h of CAMetalLayer/NSView")
    p_bounds.add_argument("--dpr", type=float, default=1.0, help="Device pixel ratio (e.g. 2.0 on Retina)")
    p_bounds.add_argument("--metal-backing-px", action="store_true", help="Treat --metal as backing pixels (divide by dpr)")
    p_bounds.add_argument("--tolerance", type=float, default=2.0, help="Allowed logical pixel delta")

    p_recipe = sub.add_parser("recipe", help="Emit the cua-driver resize-drag and overlay z-order verification recipe.")
    p_recipe.add_argument("--app", default="roundup")
    p_recipe.add_argument("--out-dir", type=Path, default=Path("/tmp/gpu-verify"))

    args = parser.parse_args(argv)

    try:
        if args.cmd == "list":
            wins = list_windows(owner_filter=args.owner)
            print(json.dumps({"count": len(wins), "windows": wins}, indent=2))
            return 0

        if args.cmd == "capture":
            wid = args.window_id
            if wid is None:
                win = find_roundup_window(owners=(args.owner,))
                if win is None:
                    print(json.dumps({"error": f"no on-screen window found for owner {args.owner!r}"}), file=sys.stderr)
                    return 1
                wid = win["window_id"]
            res = capture_window(wid, args.out, shadow=args.shadow)
            print(json.dumps(res, indent=2))
            return 0

        if args.cmd == "check-bounds":
            res = verify_surface_bounds(
                args.pane,
                args.metal,
                dpr=args.dpr,
                metal_in_backing_pixels=args.metal_backing_px,
                tolerance_px=args.tolerance,
            )
            print(json.dumps(res, indent=2))
            return 0 if res["passed"] else 1

        if args.cmd == "recipe":
            print(json.dumps(build_cua_recipe(args.app, args.out_dir), indent=2))
            return 0
    except (OSError, RuntimeError, ValueError) as exc:
        print(json.dumps({"error": str(exc)}), file=sys.stderr)
        return 2

    return 2


if __name__ == "__main__":
    raise SystemExit(main())
