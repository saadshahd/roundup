# Perf: the first open of a Pad, a Todo or Changes lays out within 16 ms (R9119a to R9119c)

Acceptance for #9119; module: `apps/desktop`. Journey stage: Enter. The click-to-final-layout time of the first open only: the Rail paint, the idle chunk loading and the Loading frame belong to #8935 (`scenarios/perf-app-start.md`), and this adds no contract, App seam command or Token. The measurement is R8935d's; the 16 ms target of `AGENTS.md` rule 7 and `docs/perf.md` is unchanged.

## Checks on main

1. The measurement and its limit: `scenarios/perf-app-start.md`, R8935d launch and first-open timing run in a workflow; `docs/perf.md` for the budgets and baselines.
2. Pad first open: `apps/desktop/src/pads/PadContent.tsx`; `apps/desktop/src/pads/PadDrawer.tsx`; `apps/desktop/src/pads/Walk.tsx`; `apps/desktop/src/pads/PadRichEditor.tsx`.
3. Todo first open: `apps/desktop/src/todos/`.
4. Changes first open: `apps/desktop/src/changes/ChangesView.tsx`; `apps/desktop/src/changes/Overview.tsx`.
5. Chunk loading kept as is: `apps/desktop/src/ui/Deferred.tsx`; `scenarios/perf-app-start.md`, R8935b and R8935c.

**R9119a the first open of a Pad lays out within 16 ms.** Given a built App past the idle chunk load, when the user opens a Pad for the first time, then the Pad's final layout is painted within 16 ms p95 of the click, as R8935d measures it. Policy: asserted by R8935d's browser run on `check`'s web lanes, never by a jsdom clock; the Pad's baseline in `docs/perf.md` and `apps/desktop/scripts/budgets/start-baseline.json` is lowered to the new reading in the same PR, never raised.

**R9119b the first open of a Todo lays out within 16 ms.** Given a built App past the idle chunk load, when the user opens a Todo for the first time, then the Todo's final layout is painted within 16 ms p95 of the click, as R8935d measures it. The owner approved on 2026-12-09 that the Todo's Comments, Refs and Pr mount one frame after the first layout, while its Header, title and Meta stay in the first frame; the closed popups of Header and Meta (Menu, Tooltip, BlockerMenu) mount one frame later behind a stand-in of the same box, with no layout shift. Policy: asserted and recorded as R9119a.

**R9119c the first open of Changes lays out within 16 ms.** Given a built App past the idle chunk load, when the user opens Changes for the first time, then the Changes final layout is painted within 16 ms p95 of the click, as R8935d measures it. Policy: asserted and recorded as R9119a.

## Gates and observers

Policy: P11's gate asks whether a faster first open shows content that is stale or incomplete as final; each surface keeps its R8935c final content. A change that makes a stage meet 16 ms by deferring its content past the measured layout fails the gate. Not in scope: the Rail paint, the idle chunk loading and the Loading frame (R8935a to R8935c). Prerequisite: R8935d's test and baselines (#9020, PR #9052) are on `main` before an implementation run measures. Validation: `loop/rules.sh vocab` and `loop/rules.sh scenario-ids` exit 0.
