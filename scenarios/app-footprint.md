# The App's footprint stays bounded while it idles (FP11555)

Module: `apps/desktop/src` (`app/events.ts`, `scrollHover.ts`, `terminal/`, `state/`). Ids: FP11555a–FP11555d. Work order: [#11555](https://github.com/saadshahd/roundup/issues/11555) (extends IP7168, U8892, CB8787). Terms: Daemon, Project, Agent, Terminal (`GLOSSARY.md`). Rule 7 holds.

Observed on `Roundup.app` `0.1.0-alpha.35538` after 22 min: the App and its WebContent held 1.26 GB (468 MB `IOSurface`, 463 MB `WebKit Malloc`, 69 `RemoteImageBufferSetProxy`), `requestAnimationFrame` ran in 30 of 36 timer ticks while idle, `work.json` held 185 `roundup:terminal-scrollback` entries (2.08 MB) and the Event replay held all 10,964 saved Events. No RPC or contract change.

**FP11555a the replay holds a bounded set of Events.** Given a Daemon whose log holds 10,964 Events, 5,571 of them `agent.resourcesChanged` for 10 Agents, when `connectEvents` replays them and a `replay` listener subscribes, then it hears the latest `agent.resourcesChanged` of each Agent and every Event of another name, and the connection holds at most one `agent.resourcesChanged` per Agent, not 5,571; a listener subscribed before the replay still hears each Event once, in order. Test: `fp11555a_replay_keeps_the_latest_resources_changed_per_agent` in `apps/desktop/src/app/events.test.ts`.

**FP11555b an idle App runs no per-frame work.** Given the App on its real page with 10 Agents and one shown Terminal, no pointer movement, no DOM change and no output for 2 s, when frames are counted, then no `requestAnimationFrame` callback runs and `document.elementFromPoint` is called 0 times. Given one DOM change, then the callbacks it needs run once and stop. Test: `fp11555b_an_idle_app_runs_no_animation_frame_callback` in `apps/desktop/src/fp11555_browser.test.ts`, counting through a wrapper installed before the App loads and first showing a moving page's callbacks, so a green run cannot mean the wrapper sees none. The cause is not yet known: the implementation PR names the caller of the idle callbacks on #11555 before it repairs.

**FP11555c startup removes every leftover Terminal scrollback entry.** Given a `work.json` holding 185 `roundup:terminal-scrollback` entries, when the App starts, whether or not storage recovery ran, then the file holds none and its size is under 100 KB. Test: `fp11555c_startup_removes_every_leftover_scrollback_entry` in `apps/desktop/src/window/storage_recovery.test.tsx`.

**FP11555d the owner's Mac holds under the Bar after 30 min (observer).** Given a promoted build with 10 Agents in 3 Projects, one Terminal shown and the rest hidden (U8892), when the App runs idle for 30 min, then `footprint <pid>` for the App and WebContent together reads under 600 MB and the `IOSurface` regions under 150 MB, and a shown-hidden-shown Terminal cycle adds none after the first. The implementation PR first records on #11555 which of the Terminal's WebGL canvases, the WebView's layers and the `kept` Events own the `IOSurface` and `WebKit Malloc` bytes, comparing one variable at a time; it does not lower a cap to hide the cause. Observer: the user on the Mac, reading `footprint` after the promote; policy.

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `pnpm --filter desktop exec vitest run -t fp11555` | exit 0, FP11555a–c selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
