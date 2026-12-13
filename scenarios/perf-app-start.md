# Perf: the Rail paints first and the rest loads on idle (R8935a to R8935d)

Acceptance for #8935; module: `apps/desktop`. Journey stage: Enter. Webview start chain and chunk loading only: the synchronous Tauri commands moving off the main thread belong to #8894, and this adds no contract, App seam command or Token.

## Checks on main

1. Start chain: `apps/desktop/src/main.tsx`; `apps/desktop/src/state/projects.ts`; `apps/desktop/src/state/connectedProject.ts`.
2. Chunks that load on first open: `apps/desktop/src/pads/PadContent.tsx`; `apps/desktop/src/pads/PadDrawer.tsx`; `apps/desktop/src/pads/Walk.tsx`; `apps/desktop/src/App.tsx`; the `Deferred` helper in `apps/desktop/src/ui/Deferred.tsx`.
3. Startup budget: `apps/desktop/scripts/budgets/startup.json` and its checker `apps/desktop/scripts/budgets/startup.mjs`, run as `check:startup` in `apps/desktop/package.json`.
4. Native perf runs: `justfile`, `perf-keystroke` and `perf-frames`; `docs/perf.md` for budgets and baselines; `scenarios/perf-terminal-ready.md` for the shared readiness wait.

**R8935a the Rail paints from the first rail.tree.** Given a launch whose Project is still settling, when the first `rail.tree` answer arrives, then the Rail shows its rows from that answer, before the Project settles, with no stale Rail shown without its age. The steps of the start chain that depend on no other step start together, not one after another. Planned test `r8935a_the_first_rail_tree_paints_before_the_project_settles` in `apps/desktop/src/`, with a fake App whose Project settle is held pending and whose `rail.tree` answers; it asserts the Rail rows and the number of start steps in flight, and starts no process or browser.

**R8935b the Pad, Todo and Changes code loads on idle.** Given the first Rail paint, when the webview goes idle, then the Pad, Todo and Changes chunks load once each, and no chunk loads for a surface the user never opens before that idle. Planned test `r8935b_pad_todo_and_changes_chunks_load_after_first_paint_on_idle` with a fake idle callback, counting chunk imports before first paint (zero), after idle (one each) and on a later open (none further).

**R8935c the first open shows no Loading frame.** Given idle has passed, when the user opens a Pad, a Todo or Changes, then no frame shows the Loading fallback and the surface mounts with its final content. Planned test `r8935c_the_first_open_of_a_pad_todo_or_changes_shows_no_loading_frame`, which fails on a rendered Loading fallback in any of the three. Policy: the 16 ms p95 from click to final layout is measured by R8935d, never asserted by a jsdom clock.

**R8935d page-start and first-open timing run in the web test harness on CI.** Given the built harness page served to Chromium with Playwright and the fake Daemon, when `check.yml` runs the web tests, then it records the time from page start to the first Rail row and the time from a click to the first open's final layout for a Pad, a Todo and Changes, and it fails when a stage is more than 10% slower than the merge-base's same stage (the median of its starts for the first Rail row, the p95 for an open), built and measured beside it with interleaved page starts in the same CI job (rule 7's same-job pair), while 300 ms and 16 ms stay the target that #8935 and #9119 work toward, with no perf workflow and no built App window. Policy: the run follows `docs/perf.md` and `scenarios/perf.md` R7 (an unmeasured stage is exit 2, never a pass); the Mac window timing stays a Mac Observer and is no CI gate. `entryGzipBytes` in `apps/desktop/scripts/budgets/startup.json` is set to the measured gzip entry size plus 5%, recorded with its build in `docs/perf.md`, and `check:startup` exits 0 against it.

## Gates and observers

Policy: P11's gate asks whether the early Rail hides a failure or shows stale rows without their age; R8935a holds it. Not in scope: a chunk the user never opens loading before idle (R8935b) and the Tauri command threading of #8894. Validation: `loop/rules.sh vocab` and `loop/rules.sh scenario-ids` exit 0.
