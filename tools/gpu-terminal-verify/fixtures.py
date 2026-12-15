#!/usr/bin/env python3
"""Canonical VT stress & visual correctness fixture generators and validator.

Generates raw UTF-8 + ANSI/CSI/OSC/APC byte streams for automated visual,
protocol, scrollback, and synchronized-update TUI verification of the native
GPU terminal (libghostty-vt + wgpu + cosmic-text).

Usage:
    python3 tools/gpu-terminal-verify/fixtures.py --out-dir /tmp/vt-fixtures
    python3 tools/gpu-terminal-verify/fixtures.py --stdout ligatures_and_styles
    python3 tools/gpu-terminal-verify/fixtures.py --validate /tmp/vt-fixtures/osc_protocol.vt
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import sys
from pathlib import Path
from typing import Callable

ESC = "\x1b"
CSI = "\x1b["
OSC = "\x1b]"
BEL = "\x07"
ST = "\x1b\\"
APC = "\x1b_"

DEFAULT_FLOOD_BYTES = 2 * 1024 * 1024  # 2 MiB exact
DEFAULT_SCROLLBACK_LINES = 10_000


def ligatures_and_styles() -> bytes:
    """Ligatures, text attributes, underline variants, 256-color, and 24-bit RGB gradients."""
    out: list[str] = [
        f"{CSI}0m{CSI}2J{CSI}H",
        f"{CSI}1m=== LIGATURES (Fira / JetBrains / SF Mono) ==={CSI}0m\r\n",
        "arrows:   ->  =>  <-  <=>  ==>  <==  |>\r\n",
        "compare:  !==  ===  >=  <=  !=  ==  ::  ::=\r\n",
        "comments: /* ligature block */  // inline  <!-- xml -->\r\n\r\n",
        f"{CSI}1m=== SGR STYLES ==={CSI}0m\r\n",
        (
            f"{CSI}1mBold{CSI}0m  "
            f"{CSI}2mDim{CSI}0m  "
            f"{CSI}3mItalic{CSI}0m  "
            f"{CSI}7mInverse{CSI}0m  "
            f"{CSI}9mStrikethrough{CSI}0m  "
            f"{CSI}1;3;9mBold+Italic+Strike{CSI}0m\r\n"
        ),
        (
            f"{CSI}4:1mSingle{CSI}0m  "
            f"{CSI}4:2mDouble{CSI}0m  "
            f"{CSI}4:3m{CSI}58:2::255:80:80mCurly-Red{CSI}59m{CSI}0m  "
            f"{CSI}4:4m{CSI}58:2::80:200:255mDotted-Cyan{CSI}59m{CSI}0m  "
            f"{CSI}4:5m{CSI}58:2::255:210:60mDashed-Gold{CSI}59m{CSI}0m\r\n\r\n"
        ),
        f"{CSI}1m=== 256-COLOR PALETTE ==={CSI}0m\r\n",
    ]

    # 256-color foreground + background sweep (16 per row)
    for row in range(16):
        cells: list[str] = []
        for col in range(16):
            idx = row * 16 + col
            fg = 0 if (idx in range(7, 16) or idx >= 244) else 15
            cells.append(f"{CSI}48;5;{idx}m{CSI}38;5;{fg}m{idx:3d}{CSI}0m")
        out.append("".join(cells) + "\r\n")

    out.append(f"\r\n{CSI}1m=== 24-BIT RGB GRADIENTS ==={CSI}0m\r\n")
    steps = 64
    for channel_name, fn in (
        ("R->G", lambda i: (255 - i * 4, i * 4, 32)),
        ("G->B", lambda i: (32, 255 - i * 4, i * 4)),
        ("B->R", lambda i: (i * 4, 32, 255 - i * 4)),
        ("GRAY", lambda i: (i * 4, i * 4, i * 4)),
    ):
        row_parts = [f"{channel_name:4s} "]
        for i in range(steps):
            r, g, b = fn(i)
            r = max(0, min(255, r))
            g = max(0, min(255, g))
            b = max(0, min(255, b))
            row_parts.append(f"{CSI}48;2;{r};{g};{b}m{CSI}38;2;{255-r};{255-g};{255-b}m ")
        row_parts.append(f"{CSI}0m\r\n")
        out.append("".join(row_parts))

    out.append(f"{CSI}0m\r\n")
    return "".join(out).encode("utf-8")


def unicode_bidi_emoji() -> bytes:
    """Arabic RTL, mixed BiDi, CJK wide glyphs, ZWJ emoji, combining marks, box-drawing & powerline."""
    out: list[str] = [
        f"{CSI}0m{CSI}2J{CSI}H",
        f"{CSI}1m=== ARABIC RTL & MIXED BIDI ==={CSI}0m\r\n",
        "RTL pure:  مرحبا بالعالم\r\n",
        "RTL long:  اختبار الطرفية الرسومية السريعة\r\n",
        "Mixed:     Hello مرحبا World بالعالم GPU 2026!\r\n\r\n",
        f"{CSI}1m=== CJK WIDE GLYPHS (2-CELL RULER) ==={CSI}0m\r\n",
        "Ruler:     12345678901234567890\r\n",
        "Japanese:  日本語テスト漢字仮名\r\n",
        "Chinese:   中文测试全角宽度对齐\r\n",
        "Korean:    한국어테스트전각정렬\r\n\r\n",
        f"{CSI}1m=== ZWJ EMOJI & SKIN TONES ==={CSI}0m\r\n",
        "Family:    👨‍👩‍👧‍👦  Technologist: 👩🏽‍💻  Flag: 🏳️‍🌈\r\n",
        "Extra:     🧑🏿‍🚀  ❤️‍🔥  👩‍🔬  🧑‍🤝‍🧑  🇺🇸  🇯🇵\r\n\r\n",
        f"{CSI}1m=== COMBINING MARKS ==={CSI}0m\r\n",
        "Accents:   e\u0301  a\u0308\u0304  o\u0302\u0323  n\u0303  u\u0308  Z\u0336\u030a\u0327\r\n\r\n",
        f"{CSI}1m=== BOX DRAWING & POWERLINE ==={CSI}0m\r\n",
        "┌─┬─┐  ╔═╦═╗  ╭───╮\r\n",
        "│A│B│  ║1║2║  │box│\r\n",
        "├─┼─┤  ╠═╬═╣  ├───┤\r\n",
        "│C│D│  ║3║4║  │ok │\r\n",
        "└─┴─┘  ╚═╩═╝  ╰───╯\r\n",
        (
            f"{CSI}48;2;45;95;180m{CSI}38;2;255;255;255m  main "
            f"{CSI}48;2;40;140;90m{CSI}38;2;45;95;180m"
            f"{CSI}38;2;255;255;255m ~/roundup "
            f"{CSI}0m{CSI}38;2;40;140;90m{CSI}0m\r\n"
        ),
    ]
    return "".join(out).encode("utf-8")


def osc_protocol() -> bytes:
    """OSC 133 A/B/C/D turns, OSC 7 PWD, OSC 0 title, OSC 7501 status, OSC 7503 picture, OSC 52 copy, links."""
    clip_b64 = base64.b64encode(b"roundup-gpu-copy").decode("ascii")
    # 1x1 RGB pixel (3 bytes = 0x20, 0x80, 0xFF) encoded in base64 for Kitty graphics APC
    kitty_pixel_b64 = base64.b64encode(bytes([0x20, 0x80, 0xFF])).decode("ascii")

    out: list[str] = [
        f"{CSI}0m{CSI}2J{CSI}H",
        # OSC 0: Window title
        f"{OSC}0;roundup-gpu-verify{BEL}",
        # OSC 7: Current working directory
        f"{OSC}7;file://localhost/tmp/roundup-verify{BEL}",
        # OSC 7501: roundup agent/terminal status
        f"{OSC}7501;state=working;label=GPU%20verify{BEL}",
        # OSC 133 Turn 1 (exit 0)
        f"{OSC}133;A{BEL}",
        f"{CSI}32muser@mac{CSI}0m:{CSI}34m/tmp/roundup-verify{CSI}0m$ ",
        f"{OSC}133;B{BEL}",
        "echo roundup-osc-turn-1\r\n",
        f"{OSC}133;C{BEL}",
        "roundup-osc-turn-1\r\n",
        f"{OSC}133;D;0{BEL}",
        # OSC 133 Turn 2 (exit 1)
        f"{OSC}133;A{BEL}",
        f"{CSI}32muser@mac{CSI}0m:{CSI}34m/tmp/roundup-verify{CSI}0m$ ",
        f"{OSC}133;B{BEL}",
        "false\r\n",
        f"{OSC}133;C{BEL}",
        "command exited with status 1\r\n",
        f"{OSC}133;D;1{BEL}",
        # OSC 7503: Kitty picture placement / roundup image marker + Kitty graphics APC
        f"{OSC}7503;id=1;cols=12;rows=4;alt=gpu-verify-probe{BEL}",
        f"{APC}Ga=T,f=24,s=1,v=1,q=2;{kitty_pixel_b64}{ST}\r\n",
        # OSC 52: Clipboard copy
        f"{OSC}52;c;{clip_b64}{BEL}",
        # Links (plain + OSC 8 explicit hyperlink)
        f"{CSI}1m=== LINKS ==={CSI}0m\r\n",
        "App link:   roundup://agent/275?project=meta-harness\r\n",
        "HTTPS link: https://example.com/roundup/gpu-terminal?ref=verify#top\r\n",
        "File link:  /Users/saad.shahd/repos/meta-harness/apps/desktop/src/Pane.tsx:42:7\r\n",
        "Rel link:   src/renderer.rs:128:15\r\n",
        (
            f"OSC 8 link: {OSC}8;id=verify-1;roundup://pad/GPU%20Terminal?project=meta-harness{ST}"
            f"Open GPU Terminal Pad{OSC}8;;{ST}\r\n"
        ),
        f"{OSC}7501;state=idle;label=done{BEL}",
        f"{CSI}0m",
    ]
    return "".join(out).encode("utf-8")


def _tui_frame(frame_idx: int) -> bytes:
    """One synchronized-update (?2026h ... ?2026l) heavy TUI redraw frame (120x40 style)."""
    accent = 30 + (frame_idx % 6) * 35
    parts: list[str] = [
        f"{CSI}?2026h",
        f"{CSI}H",
        (
            f"{CSI}48;2;24;32;48m{CSI}38;2;230;240;255m{CSI}1m"
            f" ROUNDUP GPU VERIFY TUI  frame={frame_idx:04d}  120x40  sync=2026 "
            f"{' ' * 54}{CSI}0m\r\n"
        ),
    ]
    bar_fill = (frame_idx * 3) % 60
    bar = "#" * bar_fill + "-" * (60 - bar_fill)
    parts.append(
        f"┌{'─' * 118}┐\r\n"
        f"│ Progress [{CSI}38;2;{accent};200;120m{bar}{CSI}0m] "
        f"{(bar_fill * 100) // 60:3d}%  fps=120  drop=0   {' ' * 21}│\r\n"
        f"├{'─' * 118}┤\r\n"
    )
    for row in range(34):
        line_no = frame_idx * 34 + row
        fg_r = (row * 7 + frame_idx * 13) % 256
        fg_g = (180 - row * 4) % 256
        fg_b = (80 + row * 5) % 256
        parts.append(
            f"│ {CSI}38;2;{fg_r};{fg_g};{fg_b}m"
            f"row={row:02d} seq={line_no:06d} delta=+{row:02d}ms "
            f"diff: -> => !== >= :: [pane-gpu-surface-verify] "
            f"{'█' * 8} {'░' * 8} "
            f"{CSI}0m{' ' * 21}│\r\n"
        )
    parts.append(f"└{'─' * 118}┘\r\n")
    parts.append(f"{CSI}?2026l")
    return "".join(parts).encode("utf-8")


def flood_and_tui(
    target_bytes: int = DEFAULT_FLOOD_BYTES,
    scrollback_lines: int = DEFAULT_SCROLLBACK_LINES,
) -> bytes:
    """10k scrollback stress payload + synchronized-update (?2026h/?2026l) TUI burst hitting target_bytes."""
    buf = bytearray()
    buf.extend(f"{CSI}0m{CSI}2J{CSI}H".encode("ascii"))

    # Phase 1: 10,000 scrollback lines
    for i in range(1, scrollback_lines + 1):
        color = 31 + (i % 6)
        buf.extend(
            f"{CSI}{color}mLINE {i:05d}/{scrollback_lines:05d}{CSI}0m "
            f"scrollback stress payload alpha=0x{i:04x} beta={i * 7 % 997:03d}\r\n".encode("ascii")
        )

    trailer = f"{CSI}0m\r\n".encode("ascii")

    # Phase 2: synchronized-update TUI frames until near target_bytes
    frame_idx = 0
    while True:
        frame = _tui_frame(frame_idx)
        # Reserve space for trailer + optional exact-size padding line
        if len(buf) + len(frame) + len(trailer) + 64 > target_bytes:
            break
        buf.extend(frame)
        frame_idx += 1

    # Ensure at least one synchronized frame even for small custom target_bytes
    if frame_idx == 0:
        buf.extend(_tui_frame(0))

    # Pad cleanly to exact target_bytes if below target_bytes
    remaining = target_bytes - len(buf) - len(trailer)
    if remaining > 0:
        # Emit a valid synchronized-update padding frame of exact length if possible
        prefix = f"{CSI}?2026h{CSI}H".encode("ascii")
        suffix = f"{CSI}?2026l".encode("ascii")
        if remaining >= len(prefix) + len(suffix):
            pad_len = remaining - len(prefix) - len(suffix)
            buf.extend(prefix)
            buf.extend(b" " * pad_len)
            buf.extend(suffix)
        else:
            buf.extend(b" " * remaining)

    buf.extend(trailer)
    return bytes(buf)


FIXTURES: dict[str, Callable[[], bytes]] = {
    "ligatures_and_styles": ligatures_and_styles,
    "unicode_bidi_emoji": unicode_bidi_emoji,
    "osc_protocol": osc_protocol,
    "flood_and_tui": flood_and_tui,
}


def validate_vt_stream(data: bytes) -> dict:
    """Validate UTF-8 integrity, escape-sequence well-formedness, and ?2026 sync balance."""
    errors: list[str] = []
    try:
        data.decode("utf-8")
    except UnicodeDecodeError as exc:
        errors.append(f"invalid utf-8 at byte {exc.start}: {exc.reason}")

    csi_count = 0
    osc_count = 0
    apc_count = 0
    sync_open = 0
    sync_close = 0

    n = len(data)
    i = 0
    while i < n:
        b = data[i]
        if b != 0x1B:
            i += 1
            continue

        if i + 1 >= n:
            errors.append(f"truncated ESC at byte {i}")
            break

        nxt = data[i + 1]
        if nxt == ord("["):
            # CSI: ESC [ <param 0x30-0x3F>* <intermediate 0x20-0x2F>* <final 0x40-0x7E>
            j = i + 2
            while j < n and 0x30 <= data[j] <= 0x3F:
                j += 1
            while j < n and 0x20 <= data[j] <= 0x2F:
                j += 1
            if j >= n or not (0x40 <= data[j] <= 0x7E):
                errors.append(f"malformed or unterminated CSI at byte {i}")
                break
            seq = data[i + 2 : j + 1]
            if seq == b"?2026h":
                sync_open += 1
            elif seq == b"?2026l":
                sync_close += 1
            csi_count += 1
            i = j + 1
        elif nxt == ord("]"):
            # OSC: terminated by BEL (0x07) or ST (ESC \)
            j = i + 2
            terminated = False
            while j < n:
                if data[j] == 0x07:
                    terminated = True
                    j += 1
                    break
                if data[j] == 0x1B and j + 1 < n and data[j + 1] == ord("\\"):
                    terminated = True
                    j += 2
                    break
                j += 1
            if not terminated:
                errors.append(f"unterminated OSC at byte {i}")
                break
            osc_count += 1
            i = j
        elif nxt in (ord("_"), ord("P")):
            # APC (ESC _) or DCS (ESC P): terminated by ST (ESC \)
            j = i + 2
            terminated = False
            while j + 1 < n:
                if data[j] == 0x1B and data[j + 1] == ord("\\"):
                    terminated = True
                    j += 2
                    break
                j += 1
            if not terminated:
                errors.append(f"unterminated APC/DCS at byte {i}")
                break
            apc_count += 1
            i = j
        elif 0x20 <= nxt <= 0x7E:
            # 2-byte ESC sequence
            i += 2
        else:
            errors.append(f"invalid ESC follower 0x{nxt:02x} at byte {i}")
            break

    if sync_open != sync_close:
        errors.append(f"unbalanced ?2026 sync updates: open={sync_open}, close={sync_close}")

    return {
        "valid": len(errors) == 0,
        "bytes": n,
        "sha256": hashlib.sha256(data).hexdigest(),
        "csi_count": csi_count,
        "osc_count": osc_count,
        "apc_count": apc_count,
        "sync_2026_open": sync_open,
        "sync_2026_close": sync_close,
        "errors": errors,
    }


def write_fixtures(out_dir: Path, names: list[str] | None = None) -> dict:
    """Write selected (or all) fixtures to out_dir and return a validated manifest."""
    out_dir.mkdir(parents=True, exist_ok=True)
    selected = names if names else list(FIXTURES.keys())
    manifest: dict[str, dict] = {}
    for name in selected:
        if name not in FIXTURES:
            raise KeyError(f"unknown fixture: {name}")
        payload = FIXTURES[name]()
        report = validate_vt_stream(payload)
        file_path = out_dir / f"{name}.vt"
        file_path.write_bytes(payload)
        manifest[name] = {
            "file": str(file_path),
            **report,
        }
    (out_dir / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    return manifest


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Generate or validate canonical VT verification fixtures.")
    parser.add_argument("--out-dir", type=Path, help="Directory to write .vt fixtures and manifest.json")
    parser.add_argument(
        "--only",
        nargs="+",
        choices=list(FIXTURES.keys()),
        help="Generate only the specified fixture(s)",
    )
    parser.add_argument(
        "--stdout",
        choices=list(FIXTURES.keys()),
        help="Write a single fixture raw byte stream to stdout",
    )
    parser.add_argument("--validate", type=Path, help="Validate an existing .vt file and print JSON")
    args = parser.parse_args(argv)

    if args.stdout:
        sys.stdout.buffer.write(FIXTURES[args.stdout]())
        sys.stdout.buffer.flush()
        return 0

    if args.validate:
        data = args.validate.read_bytes()
        report = validate_vt_stream(data)
        print(json.dumps(report, indent=2))
        return 0 if report["valid"] else 1

    if args.out_dir:
        manifest = write_fixtures(args.out_dir, args.only)
        print(json.dumps(manifest, indent=2))
        return 0 if all(item["valid"] for item in manifest.values()) else 1

    parser.print_help()
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
