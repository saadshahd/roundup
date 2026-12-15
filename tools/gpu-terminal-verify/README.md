# GPU Terminal Verification Harness (macOS)

Self-contained, zero-dependency Python 3 verification toolkit for Wave 2/3 native GPU terminal (`libghostty-vt` + `wgpu` + `cosmic-text`) integration. Complements `just perf` and `just perf-keystroke`.

## Components

| File | Purpose |
| --- | --- |
| `fixtures.py` | Generates & validates 4 canonical raw VT byte-stream fixtures (`ligatures_and_styles.vt`, `unicode_bidi_emoji.vt`, `osc_protocol.vt`, 2 MiB `flood_and_tui.vt`). |
| `image_diff.py` | Pure-Python PNG decoder/encoder, non-blank & dominant-color region inspector, SSIM/PSNR/changed-pixel comparator with diff PNG output, and overlay occlusion verifier (`Find`, `WaitingCard`, `PlayMarks`, `Dialog`, `Drawer`). |
| `bench_compare.py` | Compares xterm baseline JSON (`webkit-term-bench/results.json` and `perf-keystroke` JSON) against native GPU terminal measurements and enforces P7 latency/frame/RSS/reflow gates. |
| `macos_window_probe.py` | Read-only macOS `CGWindowListCopyWindowInfo` (via `ctypes` + `plistlib`) + `screencapture` helper, `.pane-screen` vs `CAMetalLayer` bounds checker, and `cua-driver` resize/overlay recipe. |

## Usage

Generate all canonical VT fixtures:

```sh
python3 tools/gpu-terminal-verify/fixtures.py --out-dir /tmp/vt-fixtures
```

Stream a single fixture directly into a terminal PTY:

```sh
python3 tools/gpu-terminal-verify/fixtures.py --stdout ligatures_and_styles
```

Inspect a screenshot region or check overlay z-order occlusion:

```sh
python3 tools/gpu-terminal-verify/image_diff.py inspect /tmp/shot.png --rect 0,0,800,600
python3 tools/gpu-terminal-verify/image_diff.py diff /tmp/golden.png /tmp/actual.png --diff-out /tmp/diff.png
python3 tools/gpu-terminal-verify/image_diff.py occlusion /tmp/base.png /tmp/find.png --name Find --rect 500,40,320,44 --diff-out /tmp/find-diff.png
```

Compare benchmarks against xterm baseline and enforce P7 gates:

```sh
python3 tools/gpu-terminal-verify/bench_compare.py \
  --baseline /private/var/folders/pl/h_yhfkss16gb172_5xbmf3340000gn/T/opencode/webkit-term-bench/results.json \
  --native /tmp/native-bench.json \
  --strict --markdown
```

Probe the running roundup window and emit the `cua-driver` recipe:

```sh
python3 tools/gpu-terminal-verify/macos_window_probe.py list --owner roundup
python3 tools/gpu-terminal-verify/macos_window_probe.py capture --owner roundup --out /tmp/roundup.png
python3 tools/gpu-terminal-verify/macos_window_probe.py check-bounds --pane 240,80,960,640 --metal 480,160,1920,1280 --dpr 2 --metal-backing-px
python3 tools/gpu-terminal-verify/macos_window_probe.py recipe --app roundup --out-dir /tmp/gpu-verify
```

## Self-tests

```sh
python3 -m unittest discover -v -s tools/gpu-terminal-verify/tests
```
