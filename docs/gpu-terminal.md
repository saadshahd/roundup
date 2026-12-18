# Native GPU Terminal

The opt-in native Terminal path behind the runtime flag `roundup.gpuTerminal` (`localStorage["roundup.gpuTerminal"] = "1"`, or the window global `__ROUNDUP_GPU_TERMINAL__`). Default stays xterm (`apps/desktop/src/terminal/emulator.ts`). Acceptance: `scenarios/gpu-terminal.md` (GT1–GT12). One-shot verification toolkit: `tools/gpu-terminal-verify/`; packaging pins: `tools/ghostty-vt/`.

## Architecture

```text
PTYS (herdr-core) ──bytes──┐
                           ▼
                ┌──────────────────────────────┐
                │ crates/ghostty-vt            │  safe wrapper over libghostty-vt (pinned C lib, MIT)
                │  ghostty-vt-sys: raw C ABI   │  VT state, scrollback, reflow, search, selection,
                │  Terminal · RenderState ·    │  Kitty graphics storage, OSC/DA effects hooks
                │  Effects hooks               │
                └──────┬───────────────────────┘
                       │ RenderState reads, Effects callbacks
                       ▼
                ┌──────────────────────────────┐
                │ crates/gpu-terminal-host     │  protocol parity, pure Rust over one Screen trait
                │  turns.rs (OSC 133, U514)    │  pictures.rs (OSC 7503, U5984) + diacritics.rs
                │  links.rs (U365, SuffixSource)│ play_lines.rs (U7889a) · mac_keys.rs (U2242/U399)
                │  daemon_replies.rs (U6146)   │  scroll_anchor.rs (U9272a–e) · crop_fit.rs
                └──────┬───────────────────────┘
                       │ FrameSnapshot, TerminalEngineEvent
                       ▼
                ┌──────────────────────────────┐
                │ crates/gpu-terminal-engine   │  session.rs per terminal_id · manager.rs registry
                │  backend.rs · frame_bridge.rs│  write → shape changed rows → render → events
                └──────┬───────────────────────┘
                       │ vertices, atlas binds
                       ▼
                ┌──────────────────────────────┐
                │ crates/gpu-renderer          │  wgpu 31 (Metal/Vulkan/DX12) · cosmic-text + swash
                │  shaper.rs · atlas.rs        │  box_drawing.rs · kitty.rs · pipeline.rs (glyph,
                │  DynamicBuffer               │  rect, image and cursor pipelines)
                └──────┬───────────────────────┘
                       │ raw-window-handle 0.6 → CAMetalLayer
                       ▼
                ┌──────────────────────────────┐
                │ crates/native/src/gpu_surface│  NSView (GpuSurfaceView) below the transparent
                │  window_host.rs · ime_view.rs│  WKWebView; CATransaction geometry; NSTextInputClient
                └──────┬───────────────────────┘
                       │ SurfaceInputEvent (keyDown/IME/pointer/scroll)
                       ▼
                ┌──────────────────────────────┐   Tauri plugin (feature `gpu-terminal`):
                │ apps/desktop/src-tauri/      │   gpu_terminal.rs: 22 ipc commands + 6 events
                │  gpu_terminal.rs             │   (EVENT_INPUT/LINK/FRAME/ROWS/SCROLL/FOCUS)
                └──────┬───────────────────────┘
                       ▼
                ┌──────────────────────────────┐
                │ apps/desktop/src/terminal/   │  nativeEmulator.ts implements the Emulator
                │  nativeEmulator.ts           │  contract; Pane.tsx draws its HTML surfaces above;
                │  lazyEmulator.ts (flag)      │  lazyEmulator.ts picks xterm or native per flag
                └──────────────────────────────┘
```

Layer rules: one Screen trait (`gpu_terminal_host::contract::Screen`) decouples protocol parity from VT state; one `TerminalBackend` trait decouples the engine from the Tauri plugin; only `ghostty-vt-sys` links `libghostty-vt` (`links = "ghostty-vt"`, so `rupd` never does — `tools/ghostty-vt/audit.py --daemon-bin` fails any build where it does).

Data flow, one keystroke: `keyDown:` on `GpuSurfaceView` → `SurfaceInputEvent::Key` → Tauri event `gpu-terminal:input` → `nativeEmulator.ts` → `gpu_terminal_write` → engine → `KeyEncoder`/`MacKeyEvent` bytes → PTY; the shell's echo re-enters as output bytes, libghostty-vt marks rows dirty, the engine shapes only changed rows, `wgpu` draws to the `CAMetalLayer`, and `firstRectForCharacterRange` maps the cursor cell for the IME window.

IPC surface (frozen Wave 1 contract, `crates/gpu-terminal-host/src/contract.rs`): commands `gpu_terminal_attach`, `set_rect`, `detach`, `write`, `resize`, `set_theme`, `set_font`, `focus`, `scroll`, `scroll_to_bottom`, `find`, `selection`, `serialize`, `turns`, `play_lines`; events `gpu-terminal:input|link|frame|rows|scroll|focus`.

## Vocabulary audit (GLOSSARY.md, AGENTS.md rule 6)

`loop/rules.sh vocab` scans every Rust public name under `crates/*/src` and `apps/desktop/src-tauri/src`. On this branch head (`d179aca56a`) it fails with three findings; the TypeScript exports of `nativeEmulator.ts`/`lazyEmulator.ts` are not machine-scanned and were audited by hand (clean, including `isGpuTerminalEnabled`, `createNativeGpuEmulators`, `themeToPalette`, `parseRgba`).

| # | Identifier | Where | Avoid word (term) | Fix for Wave 3 |
|---|---|---|---|---|
| 1 | `GpuPipelines.overlay_cursor_buffer` | `crates/gpu-renderer/src/pipeline.rs:212`, read at `renderer.rs:642` | `overlay` (Bubble) | Rename to `cursor_rect_buffer`: it holds the cursor's `RectInstance` geometry, nothing else |
| 2 | `DynamicBuffer::upload` | `crates/gpu-renderer/src/pipeline.rs:47` | `upload` (Pasted image) | Rename to `write` (mirrors `wgpu::Queue::write_buffer`) and update its two callers |
| 3 | `GHOSTTY_TERMINAL_OPT_DESKTOP_NOTIFICATION` | `crates/ghostty-vt-sys/src/terminal.rs:339` | `notification` (Signal) | The name copies the C header verbatim; the constant is an `i32` option id, not an ABI symbol, so ours may rename (e.g. `…_OPT_DESKTOP_EVENT`) while keeping value `30` and a comment naming the C spelling — or record an explicit `-sys` exception in `GLOSSARY.md`. Wave 3 picks one; leaving it fails `just check` |

Non-violations checked on purpose: `GpuTerminalSession`'s "session" is Terminal-scoped, not an Agent name (Agent's Avoid list); no public name in the five crates uses `process`, `console`, `popup`, `tunnel`, `invite`, `task`, `assignee` or `scratchpad`.

## Reuse (AGENTS.md rule 9)

Every new dependency across the five crates, the surface host and packaging, with what was considered and why it lost. Versions are what `Cargo.lock` resolves; release/maintenance dates from crates.io (checked 2026-12-15).

**Selected: libghostty-vt (vendored C library, MIT).** Pinned Ghostty commit `c390e717dcda5a6ea85895c5bb3de9b768de85f2` (`libghostty-vt` `1.1.1-dev`), built by `tools/ghostty-vt/build.sh` with Zig `0.17.1` (`-Demit-lib-vt -Doptimize=ReleaseFast -Dsimd=true`), SHA-256-pinned per target in `tools/ghostty-vt/manifest.json`; stripped dylib 1.93 MB, only `libSystem.B.dylib` beside it, all 211 exported symbols `ghostty_`-prefixed ([source](https://github.com/ghostty-org/ghostty), [docs](https://ghostty.org/docs)). It supplies what the path needs from one vendor: VT state, scrollback, reflow, wide/CJK grapheme handling, Kitty graphics storage, OSC/DA effect hooks — the App's Terminal reference is Ghostty itself, so its state machine is the fidelity target.

| Considered | Version (released) | Licence | Why it lost |
|---|---|---|---|
| [`vt100`](https://crates.io/crates/vt100) | 0.18.1 (2026-10-19; active, 26.6 M downloads) | MIT | Pure-Rust state only: no Kitty graphics protocol, no OSC 7501/7503 effect surfaces, no built-in search/selection/copy-out machinery, and no shared upstream with the Ghostty fidelity target; parity work would be unbounded |
| [`alacritty_terminal`](https://crates.io/crates/alacritty_terminal) | 0.26.0 (2026-04-06; active) | Apache-2.0 | State machine without effects hooks for roundup's protocols; reflow and Unicode behaviour differ from Ghostty's (different fidelity target), and its grid is coupled to Alacritty's renderer expectations |
| [`ghostty-web`](https://www.npmjs.com/package/ghostty-web) (+ forks) | 0.4.0 (npm, ~1 a old) or 2026 forks | MIT | A WebAssembly build for the browser: it runs inside the webview, which is exactly the xterm path the flag escapes; it cannot own a `CAMetalLayer` `NSView` behind the `WKWebView`, and no upstream release ships the pinned dev commit, so the WASM would come from a third-party fork |

**Selected: [`wgpu`](https://crates.io/crates/wgpu) 31.0.1** (2026-12-05; gfx-rs, very active, 63 M downloads; MIT OR Apache-2.0) with `metal`, `vulkan`, `dx12` features and WGSL shaders. One pipeline graph on every backend; `create_surface` accepts the `CAMetalLayer` through `raw-window-handle` 0.6, so the renderer never touches AppKit.

| Considered | Why it lost |
|---|---|
| Raw [`objc2-metal`](https://docs.rs/objc2-metal) bindings | Hand-written pipeline, argument buffer, drawable and swapchain management per backend; no shader compiler (WGSL/naga); every non-Metal lane (Linux CI, screenshots) lost |
| [`ash`](https://crates.io/crates/ash) | Vulkan-only: on macOS it drags MoltenVK in as a runtime dependency (bundle size, licence and updater surface) and still leaves the Metal-native path second-class |

**Selected: [`cosmic-text`](https://crates.io/crates/cosmic-text) 0.19.0** (2026-04-22; active; MIT, [pop-os/cosmic-text](https://github.com/pop-os/cosmic-text)) with the `shape-run-cache` feature, which pulls in [`swash`](https://crates.io/crates/swash) 0.2.11 (2026-12-14; MIT, [dfrg/swash](https://github.com/dfrg/swash)) as the scale/raster backend. Supplies Unicode script itemisation, `rustybuzz` shaping (ligatures, Arabic joining), BiDi resolution, font fallback and a run cache — the four hard cases of GT2 in one dependency.

| Considered | Why it lost |
|---|---|
| [`glyphon`](https://crates.io/crates/glyphon) 0.12.0 (2026-07-09; active; MIT OR Apache-2.0) | A complete text renderer with its own atlas and pipelines; adopting it would replace our row-dirty pipeline and conflict with the box-drawing, Kitty-image and cursor layers that must interleave per frame; its text-object API is not a terminal grid |
| CoreText-only shaper (macOS-native) | macOS-only lane: the engine's headless rendering (CI PNG evidence, Linux builds) would need a second shaper; CoreText gives no BiDi run splitting for a grid and no cross-platform caching |

**Selected: [`etagere`](https://crates.io/crates/etagere) 0.3.1** (2026-11-30; active; MIT OR Apache-2.0, [nical/etagere](https://github.com/nical/etagere)) for glyph-atlas rectangle packing.

| Considered | Why it lost |
|---|---|
| [`guillotiere`](https://crates.io/crates/guillotiere) 0.7.0 (2026-03-18; same author's older library) | Larger API surface (allocation framing, multi-level) for one shelf atlas job; `etagere` is its slimmed successor and what `glyphon` itself uses |

**Selected: [`url`](https://crates.io/crates/url) 2.5.9 + [`percent-encoding`](https://crates.io/crates/percent-encoding) 2.3.2** (2026-11-20 / 2026; servo/rust-url, the ecosystem standard; MIT OR Apache-2.0) for OSC 7 `file://` parsing and link scheme handling.

| Considered | Why it lost |
|---|---|
| [`psl`](https://crates.io/crates/psl) 2.1.279 (2026-12-14; active; MIT) | A second, static snapshot of the public-suffix list compiled into every binary; the parity source is `tldts`'s bundled list, already shipped as the webview chunk the U365b gate reads (entry budget R3800) |
| [`publicsuffix`](https://crates.io/crates/publicsuffix) 2.x (2026; active; MIT) | Ships no list — the caller supplies it, which is precisely what our `SuffixSource` trait already does, so it adds nothing |
| Hand-rolled OSC 7 / URL parsing | `url` is a tested parser; the token scans that remained hand-written (`links.rs`, `play_lines.rs`) walk char indices with TypeScript-equal lazy-suffix and escaped-space semantics that a backtracking `regex` would re-derive, not simplify |

**Support crates** (each a one-job standard): [`thiserror`](https://crates.io/crates/thiserror) (workspace), [`bytemuck`](https://crates.io/crates/bytemuck) 1.25.2 for `Pod` vertex uploads, [`bitflags`](https://crates.io/crates/bitflags) 2.13.2 for `CellFlags`, [`rustc-hash`](https://crates.io/crates/rustc-hash) 2.1.3 for the dirty-row cache keys, [`pollster`](https://crates.io/crates/pollster) 1.0.3 to drive `wgpu`'s async init on the main thread. All MIT OR Apache-2.0, all ecosystem standards for their exact job.

**Surface host, custom code with named candidates.** No maintained crate provides a `CAMetalLayer`-backed `NSView` composited below a Tauri `WKWebView` with an `NSTextInputClient` and a firstResponder handoff, so `crates/native/src/gpu_surface*` is custom (`objc2` 0.6 + `objc2-app-kit` 0.3 + `objc2-quartz-core` 0.3 — installed dependencies, with the `CALayer`/`CAMetalLayer`/`CATransaction` features added — and `raw-window-handle` 0.6). Candidates: `tauri-nspanel` (already installed) reparents whole windows into panels and cannot insert a subview below the webview; `wry`'s own layer logic is internal to its window creation and not reusable per view; screen-capture helpers and `metal-rs`-style bindings target capture, not input. `raw-window-handle` was kept as the seam so `wgpu` wraps the layer without AppKit types.

**Bindings, hand-written.** `ghostty-vt-sys` declares the 211-symbol subset by hand against the pinned headers instead of `bindgen`: no build-time dependency or generated-name audit, struct layouts copied field-for-field with `SAFETY:` discipline, and every C enum bound as an `i32` alias plus constants so an unknown header value cannot be UB. `bindgen` was considered and rejected for one pinned header set this small (562 KB of headers, the wrapper covers the subset).

**CI staging.** The `rust`, `cache` and `mac` jobs in `.github/workflows/check.yml` cache `~/.cache/roundup/ghostty-vt` under `manifest.json`'s hash and call `tools/ghostty-vt/ci-stage.sh`: it stages the pinned library via `build.sh` (with `-Dcpu=baseline` so cached objects run across runners), verifies `SHA256SUMS` and every pinned header checksum against `manifest.json`, exports `GHOSTTY_VT_LIB_DIR`/`GHOSTTY_VT_INCLUDE_DIR`/`LD_LIBRARY_PATH`, and on Linux installs the software Vulkan driver (`mesa-vulkan-drivers`, `libvulkan1`) the headless wgpu adapter request falls back to. `fetch.sh` remains for approved local/prebuilt binary checksum verification.

**Packaging: Tauri bundler.** The release binary ships through the installed Tauri CLI 2.12.4 and `bundle.macOS.files`/`externalBin`, exactly as `docs/app-bundle.md` records for the sidecar; the libghostty-vt dylib lands in `Contents/Frameworks/` and `tools/ghostty-vt/audit.py` verifies sizes, `otool -L` entries and the rupd non-linking rule. [CrabNebula cargo-packager](https://github.com/crabnebula-dev/cargo-packager) 0.11.8 (2025-11-27, MIT OR Apache-2.0) was considered and rejected: it does not consume Tauri's bundle configuration or build hooks, so it would add a second packaging entry point for the same bundle.

## Real-Mac verification runbook

Everything below runs on the user's Mac with their consent: the keystroke run opens a window over the screen (`docs/perf-keystroke.md`'s safety note) and the window probe only reads. No step starts a real vendor turn.

```sh
# 0. One-time: build the pinned libghostty-vt and audit it
tools/ghostty-vt/build.sh /tmp/ghostty-vt-staging
tools/ghostty-vt/audit.py --staging /tmp/ghostty-vt-staging
tools/ghostty-vt/audit.py --daemon-bin target/release/rupd

# 1. Toolkit self-tests and canonical fixtures
python3 -m unittest discover -v -s tools/gpu-terminal-verify/tests
python3 tools/gpu-terminal-verify/fixtures.py --out-dir /tmp/vt-fixtures

# 2. Turn the flag on and build the release App
just app-bundle
# in the running App's webview console (or dev build before launch):
#   localStorage.setItem("roundup.gpuTerminal", "1")   // then reload

# 3. Compositing and bounds probes (read-only)
python3 tools/gpu-terminal-verify/macos_window_probe.py list --owner roundup
python3 tools/gpu-terminal-verify/macos_window_probe.py capture --owner roundup --out /tmp/roundup.png
python3 tools/gpu-terminal-verify/macos_window_probe.py check-bounds --pane 240,80,960,640 --metal 480,160,1920,1280 --dpr 2 --metal-backing-px
python3 tools/gpu-terminal-verify/macos_window_probe.py recipe --app roundup --out-dir /tmp/gpu-verify

# 4. Stream a fixture into a Terminal to eyeball GT1/GT2, then diff a capture against the golden
python3 tools/gpu-terminal-verify/fixtures.py --stdout ligatures_and_styles
python3 tools/gpu-terminal-verify/image_diff.py diff /tmp/golden.png /tmp/roundup.png --diff-out /tmp/diff.png
python3 tools/gpu-terminal-verify/image_diff.py occlusion /tmp/base.png /tmp/find.png --name Find --rect 500,40,320,44 --diff-out /tmp/find-diff.png

# 5. Perf gates (R12 opt-in; ~40 s per run; AC power, Low Power Mode off, quiet machine)
ROUNDUP_ALLOW_WINDOW=1 just perf-keystroke
ROUNDUP_ALLOW_WINDOW=1 just perf-keystroke --flood

# 6. Judge the reports against the gates (GT10–GT12)
python3 tools/gpu-terminal-verify/bench_compare.py \
  --baseline /tmp/xterm-results.json \
  --native /tmp/native-bench.json \
  --strict --markdown

# 7. Engine-side gates without a window (CI-runnable headless figures)
GHOSTTY_VT_LIB_DIR=/tmp/ghostty-vt-staging/lib cargo test -p gpu-terminal-engine --test e2e_vt_to_gpu
GHOSTTY_VT_LIB_DIR=/tmp/ghostty-vt-staging/lib cargo test -p ghostty-vt
```

Expected gates (`tools/gpu-terminal-verify/bench_compare.py` `GATES`): idle keystroke p95 < 16.0 ms and flood keystroke p95 < 16.0 ms, zero dropped keys each; 120×40 GPU frame p95 < 2.0 ms; 10× filled RSS < 100.0 MiB (xterm baseline 184.0 MiB); 10k-line resize/reflow < 5.0 ms. `--strict` exits 1 on any miss and prints the failing gate rows; run the probes with `-NSAppSleepDisabled YES` behaviour as the recipe records, and treat a covered, napped or loaded run as invalid, never a pass (R21).
