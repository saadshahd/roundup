# The App's footprint stays bounded while it idles (FP11555)

Module: `apps/desktop/src` (`app/events.ts`, `scrollHover.ts`, `terminal/`, `state/`). Ids: FP11555a–FP11555f. Work order: [#11555](https://github.com/saadshahd/roundup/issues/11555) (extends IP7168, U8892, CB8787). Terms: Daemon, Project, Agent, Terminal (`GLOSSARY.md`). Rule 7 holds.

Observed on `Roundup.app` `0.1.0-alpha.35538` after 22 min: the App and its WebContent held 1.26 GB (468 MB `IOSurface`, 463 MB `WebKit Malloc`, 69 `RemoteImageBufferSetProxy`), `requestAnimationFrame` ran in 30 of 36 timer ticks while idle, `work.json` held 185 `roundup:terminal-scrollback` entries (2.08 MB) and the Event replay held all 10,964 saved Events. No RPC or contract change.

**FP11555a retired.** The App no longer holds `agent.resourcesChanged` samples: `events.subscribe` replays only the names the App reads (ERN11665b in `scenarios/event-replay-names.md`), so the bounded-replay clause has no subject.

**FP11555b an idle App runs no per-frame work.** Given the App on its real page with 10 Agents and one shown Terminal, no pointer movement, no DOM change and no output for 2 s, when frames are counted, then no `requestAnimationFrame` callback runs and `document.elementFromPoint` is called 0 times. Given one DOM change, then the callbacks it needs run once and stop. Test: `fp11555b_an_idle_app_runs_no_animation_frame_callback` in `apps/desktop/src/fp11555_browser.test.ts`, counting through a wrapper installed before the App loads and first showing a moving page's callbacks, so a green run cannot mean the wrapper sees none. The cause is not yet known: the implementation PR names the caller of the idle callbacks on #11555 before it repairs.

**FP11555c startup removes every leftover Terminal scrollback entry.** Given a `work.json` holding 185 `roundup:terminal-scrollback` entries, when the App starts, whether or not storage recovery ran, then the file holds none and its size is under 100 KB. Test: `fp11555c_startup_removes_every_leftover_scrollback_entry` in `apps/desktop/src/window/storage_recovery.test.tsx`.

**FP11555d the owner's Mac holds under the Bar after 30 min (observer).** Given a promoted build with 10 Agents in 3 Projects, one Terminal shown and the rest hidden (U8892), when the App runs idle for 30 min, then `footprint <pid>` for the App and WebContent together reads under 600 MB and the `IOSurface` regions under 150 MB, and a shown-hidden-shown Terminal cycle adds none after the first. The implementation PR first records on #11555 which of the Terminal's WebGL canvases, the WebView's layers and the `kept` Events own the `IOSurface` and `WebKit Malloc` bytes, comparing one variable at a time; it does not lower a cap to hide the cause. Observer: the user on the Mac, reading `footprint` after the promote; policy.

**FP11555e a hidden GPU Terminal gives up its drawables and keeps its session.** Given a GPU Terminal shown with output on its screen, when it is hidden (U8892g), then once the hide has returned its native surface holds no drawable and no render target for its surface id, its engine session is still held, and its screen is unchanged; and when it is shown again, then it draws from that session and `gpu_terminal_attach` replays no snapshot. Given 10 GPU Terminals in 4 Projects with one shown, then the drawables held are those of the shown Terminal alone, whatever `MAX_LIVE_EMULATORS` (U8892j) is. Tests: `fp11555e_a_hidden_gpu_terminal_holds_no_drawable_and_keeps_its_session` in `apps/desktop/src-tauri/src/gpu_terminal/tests.rs` (fake surface counting live drawables per surface id, as U8892k does; reads 0 after a hide, fails when the session is dropped), and `fp11555e_showing_a_hidden_gpu_terminal_replays_no_snapshot` in `apps/desktop/src/terminal/nativeEmulator.test.tsx` (fake caller; fails when a show sends a snapshot or a second attach). The cap is not lowered to pass.

**FP11555f a hidden GPU Terminal keeps no surface of its size.** Given a GPU Terminal's real `CAMetalLayer` that has shown frames in a window, when it is hidden and its drawables are released (FP11555e) on a thread that lives on, then the process holds no `IOSurface` of the Terminal's size. A layer keeps its old drawables until it presents new ones, and its last shown one while its view is on screen, so the hidden view leaves the view tree and the release presents. Test: `fp11555f_a_released_gpu_terminal_keeps_no_surface_of_its_size` in `crates/native/src/gpu_surface/host/release_tests.rs`, on a Mac only: the CI lanes build `native` without `gpu-terminal`.

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `pnpm --filter desktop exec vitest run -t fp11555` | exit 0, FP11555b–c and FP11555e web test selected | command, exit code, failed test or missing selection |
| `cargo nextest run -p desktop fp11555e` | exit 0, FP11555e selected | command, exit code, failed test or missing selection |
| `cargo test -p native --features gpu-terminal --lib -- fp11555f_a_released_gpu_terminal_keeps_no_surface_of_its_size` on a Mac, in the Atlas helper with `ROUNDUP_ALLOW_WINDOW=1` | exit 0 | command, exit code, surfaces kept |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
