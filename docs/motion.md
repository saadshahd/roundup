# Motion

Accepted implementation target: U3010a–d in `scenarios/ui-motion.md`, commissioned by #3790; implementation is #3821. This document specifies the migration; the Implementation slices heading records partial delivery, not a completed migration or performance pass. M1–M11 below replace the earlier CSS engine/adoption gate. `docs/quality-target.md` and a C10 scenario heading are absent on origin/main; #3790 supplies those requirements directly.

## Motion requirements

| Requirement | Trigger and result | Observer |
| --- | --- | --- |
| M1 | Keys, keyboard list moves, tab switches and Return/Space activation (a Project tab opened by the pointer slides its fill, by key it is instant; WB6): final state/focus by next frame, no timed effect, even during pointer motion. There are exceptions. Closing a Project tab, adding one and the queue's `Mark done` move the same by key and by pointer (WB6). A panel size change started by a key (the Rail fold, and the Bench and Drawer opening, closing, rotating and maximising) slides in about 150 ms from one token (`--duration-key`), and under reduced motion takes M10's opacity preset. The steps of a rename (frame, check, highlight) run the same for a key and a pointer; none gates input, so Enter and Escape act on the next frame (U8132) | U3010b behavioral App seam plus rendered key interruption |
| M2 | Enabled pointer press: scale 1→0.97 in 100 ms; release/cancel/blur returns to 1 in 100 ms; no added background; a Project tab stays still (U6220b) | U3010b rendered press/cancel (CSS `scale` on `[data-pressed]`; `motion` remains in `ink/KindGlyph.tsx`, `pads/PadRichEditor.tsx`); disabled action regression |
| M3 | Pointer Drawer, Shelf and Terminal Bubble: Motion spring, duration target 250 ms, bounce ≤0.1, retarget displayed position and velocity | U3010b continuity trace; existing focus/resize regressions |
| M4 | Pointer App-rendered menu/popover: trigger-corner scale 0.96→1 and opacity 0→1, 150 ms enter, 100 ms exit | U3010b rendered placement/exit; Ark focus/action test |
| M5 | Pointer/incoming reorder, nest, add/remove: Motion layout, 200 ms; no height keyframes | U3010c measured Solid layout probe and source review |
| M6 | Dragging: the held row follows the pointer on its ground with no outline; rows make room in proportion to the pointer; returns, cancels and refusals move from the drawn place on `--duration-reorder` / `--easing-out`; the drop shows at release, and a committed drop uses M5 | U3010c rendered drag; #3540 owns shared drag behavior |
| M7 | Acknowledged non-key Todo completion: tick draws, row starts folding at acknowledgement +300 ms through M5; data/count changes immediately | U3010c fake-clock lifetime and rendered tick/fold |
| M8 | Clipboard success: activated control's label “Copied” for 1.5 s, through one helper; rejection shows failure line | U3010c fake clipboard/clock and every rendered caller |
| M9 | Kind change: 150 ms glyph crossfade; only working rotates at rest | U3010c rendered Kind transitions; P3 attention regression |
| M10 | One live preference source, no `!important`: all movement becomes 150 ms opacity fade, final geometry/focus next frame; no loop/replay; keys stay instant, except M1's key-started panel changes, which take this preset; the open tab's fill and the closing tabs' gap jump, and queue words only fade (WB6) | U3010b/d live switch, rendered reduced variants and source review |
| M11 | Only transform/opacity interpolate; all settings resolve Tokens; every App-owned effect appears in the inventory or is deleted | U3010a/d source inventory, critic and bundle observation |
| M12 | Pointer fold or unfold of any list (Rail sections, Workstreams, idle fold, Rail footer list, Shelf owner groups, Todos done fold, Disclosure, Tree branches): one shared helper (`ui/fold.ts`), one Motion layout projection on M5's duration and easing, final layout committed once; the pressed row and scroll offset stay; a second press retargets; a key folds at once (M1); reduced motion is M10's fade | U6398a-d shared-helper call counts, critic and frame probe |

These are policy and rendered obligations except the named behavior tests in the scenarios. Tests do not assert timing curves, geometry, exact copy or computed styles. “250 ms spring” means the duration parameter, not a claim that physics ends at exactly 250 ms. Report actual settling time and overshoot.

## Accepted effects

Key source overrides the preset to instant, except a key-started panel size change (M1), which slides on `--duration-key`. Under reduced motion every non-key movement below uses the single 150 ms opacity preset, final geometry is immediate and loops stop. Static state changes stay instant. All times/scales/curves/spring parameters are Token values; this table gives targets, not permission for caller literals. The existing easing Token may supply tweens; it is no longer the only allowed curve.

| Surface / source | Purpose / family | Target preset / properties | Exit / interruption | Acceptance |
| --- | --- | --- | --- | --- |
| Enabled control / pointer down and release | Feedback / press | 0.97 scale, 100 ms each leg; transform | Release/cancel/lost capture/blur returns to 1; disabled stays still | U3010b M2; U133/U510/U3528 |
| Drawer / pointer open-close | Spatial consistency / slide | Motion spring, 250 ms, bounce ≤0.1; transform/opacity | Retarget current position/velocity; inert exit; one settled Terminal fit | U3010b M3; U5/U40/U111/U430 |
| Shelf / pointer open-close | Spatial consistency / slide and scrim | Same spring; transform/opacity | Reserved mode commits final centre width once and fits at settlement; overlay never fits | U3010b M3; U370/U371 |
| Terminal Bubble / pointer open-close | Spatial consistency / spring | Same spring; transform/opacity | Current position/velocity; existing single-bubble placement/focus | U3010b M3; U2580a amended |
| Shelf / edge peek | Spatial consistency / slide, no scrim | Same spring; transform only | Covers the centre and reserves nothing, so no fit; use commits the reserved width at once, with one fit; reduced motion appears and leaves instantly | U6224 |
| Drawer, Shelf, Bubble, Help, Leader, Switcher / key open-close | Immediate access / none | 0 | Cancel stale effects; final content/focus next frame | U3010b M1; U2580a |
| Rail fold, Bench and Drawer open, close, rotate and maximise / key | Spatial consistency / slide | Same path as the pointer's, in about 150 ms from `--duration-key`; transform only | A press during it reverses from the drawn place; one settled Terminal fit; reduced motion is M10's fade | U6228g, U6837a; M1 |
| Project tab / pointer open of another tab | Spatial consistency / slide | The open fill slides and stretches from the old tab to the new, `--duration-reorder`, `--easing-out`; transform | A second click takes over from the drawn place; key open is instant | WB6 |
| Project tab / close | Spatial consistency / slide | Later tabs and the plus slide into the gap, `--duration-layout`; transform | Start from where drawn; same by key and pointer | WB6 |
| Project tab / add | Feedback / fade | Opacity on `--duration-key` | None | WB6 |
| Queue / another item after a pointer | Feedback / slide | New words 8 px from the side walked and fade in on `--duration-key`, old go 8 px the other way on `--duration-press`; transform, opacity | Key walks are instant | WB6 |
| Queue / Mark done | Feedback / tick | Glyph to a green check, old words stay 70% of `--duration-tick`, then leave left; next words in from the right on `--duration-key` | A second press does nothing | WB6 |
| Queue / last one marked done | Feedback / fade | `All clear` on `--duration-copy`, fading over the last 12% | A new ask ends it | WB6 |
| Help, Leader, Switcher / pointer | Immediate access / none | 0 | Existing immediate dismissal/focus | U2580a |
| App-rendered menu/popover / pointer open-close | Spatial consistency / corner entrance | Scale 0.96→1 plus fade, 150 ms in, 100 ms out | Resolved trigger origin follows Ark placement; exit inert; key immediate | U3010b M4 |
| Web modal and scrim / pointer | Feedback / fade | Existing 120 ms crossfade Token; opacity | Current opacity; Ark owns focus/dismissal; key immediate | U3512; U3010b/d |
| Rename field / start, commit, cancel | Feedback / crossfade | Frame opacity on `--duration-crossfade`, `--easing-out`; no size or text change | Inert until the fade ends; same for a key and a pointer (M1 exception); reduced motion is instant | U8132 |
| Rename check / a changed name | Feedback / pop | Scale `--scale-small` to 1 and opacity, `--duration-press`, `--easing-out`; transform/opacity | Scales out the same way when the name matches again or on cancel; reduced motion is instant | U8132a |
| Renamed row, tab or title / acknowledged user rename | Feedback / highlight | `--accent` layer, opacity `--highlight-peak` to 0, `--duration-ring`, `--easing-out` | Never replays on remount, Project switch or reload; none for a rename the user did not make; reduced motion shows none | U8132b |
| Renamed Pad / name sorts elsewhere | Spatial consistency / slide | Motion `animateLayout`, `--duration-layout` (M5); transform | Highlight rides it; reduced motion lands at once with M10's fade | U8132d |
| Toast / arrival | Feedback / edge lift | Existing 200 ms enter Token/easing; transform/opacity | Current displayed state; no new alert eligibility | U3793; U3010a/d |
| Toast / expiry or dismissal | Feedback / fade toward the top edge | Existing 150 ms exit Token/easing; transform/opacity | Existing timer pauses on hover only (UNL2a); keyboard dismissal immediate | U3791/U3793; U3010a/d |
| Toast time bar / visible timer | Time left / drain | Existing 5 s notice, 10 s failure, linear; transform | Pause with timer; reduced motion settles bar/fades instead of draining | U3790/U3791 amended by U3010d M10 |
| Permission Card / answer | Result / fade to line | Existing 150 ms fold Token; opacity | Existing identity/focus/acknowledgement; key immediate | U3795; U3010a/d |
| App rows (including Todo) / pointer or incoming add/remove, done fold, nest, committed reorder | Structural continuity / layout | Motion `animateLayout`, 200 ms; transform/opacity | Authoritative layout committed once; retarget displayed projection; removed content inert | U3010c M5; U53/U156 amended |
| Rail content rows, Shelf Todo/Pad rows, Switcher content results, Inbox Agent/comment rows, Project overview entries, Made deliverable rows, fresh Import candidate checkboxes / navigation, name-prefix and range or all selection | Immediate access / none | 0 | Ark collection updates focus/selection synchronously; no mutation or Drawer activation | U3787c App and dense rendered observers |
| Todo/Pad Drawer, Shelf single/selection and Clear done / Delete, acknowledged Undo feedback, restore or retry | Immediate access / none | 0 | Dispatch before feedback; persistent Project-scoped live overlay; no focus move; retain receipt through dismissal and Project reopen | U3787a App lifetime and rendered observers |
| Todo / keyboard mutation or list move | Immediate access / none | 0 | Final order/focus identity next frame; no retirement hold | U3010b/c M1 |
| Todo / acknowledged non-key completion | Feedback / tick then retirement | Tick revealed with transform/opacity during 300 ms hold; M5 fold follows | No animation before acknowledgement; refusal keeps row/cause; no replay on mount/switch | U3010c M7; U3770/U3771 amended |
| Inbox row / pointer or incoming expand/collapse/arrival/fold/group move | Structural continuity / layout and fade | Motion layout 200 ms; transform/opacity | Retarget projection; no height keyframes; folded content inert | U3770e amended; U3010c M5 |
| Order context parts/list / change | No accepted independent effect | Instant; remove width/opacity transitions | Data updates at once | U3010a M11 |
| Todo comment / arrival | No accepted independent entrance | Instant; delete `todo-comment-in` | Existing comment identity and scroll ownership | U3010a M11 |
| Tool-call details / pointer fold | Structural continuity / layout | Motion layout 200 ms; transform/opacity | Final geometry once; no `call-fold` height keyframes; key immediate | U3010a/c M5/M11 |
| Rail sections, Workstreams, idle fold, Rail footer list, Shelf owner groups, Todos done fold, Disclosure, Tree branches (Pads, Fork sheet) / pointer fold or unfold | Structural continuity / layout and fade | One shared fold helper: Motion layout 200 ms on M5's easing; transform/opacity, chevron turn | Press reverses from the drawn place; data change retargets; pressed row and scroll stay; key immediate (M1); reduced motion 150 ms fade | U6398a-d M5/M11 |
| Project map / pointer zoom into or out of a folder | Spatial consistency / zoom | Two elements, the old level and the new one, each with one transform and one opacity: the old level grows past the edges and fades, the new one grows in from the clicked tile, `--duration-layout`, `--easing-out` | A click during it ends it at once and starts the next; key zoom is immediate (M1); reduced motion is a 150 ms opacity fade | PM2d M1/M11 |
| Project map / pointer switch of lines \| files | Structural continuity / layout | Motion `animateLayout` on the level in view, `--duration-layout`, `--easing-out`; every tile moves and its ground resizes by transform, the text is never scaled | Retargets from the drawn place; key switch is immediate (M1); reduced motion is a 150 ms opacity fade | PM3a M1/M5/M11 |
| Project map / pointer switch of Folders \| Kinds | Feedback / crossfade | Two elements, the old top level and the new one, opacity only, `--duration-crossfade` | A switch during it ends it at once and starts the next; key switch is immediate (M1); reduced motion is a 150 ms opacity fade | PM3b M1/M11 |
| Scrollbar thumb / pointer enter-leave | Feedback / fade | Existing 200 ms Token/easing; opacity | Retarget opacity; no interpolated color | U3747; U3010a/d |
| Right-edge grip, lifted row and landing slot / drag hold | Direct manipulation / none | No floating label; rows make room in proportion to the pointer, and returns, cancels and refusals move from the drawn place on `--duration-reorder` / `--easing-out`; keyboard/reduced motion instant | Escape/outside cancels and returns focus to the initiating grip; the drop shows at release; on commit M5; no outline | U3010c M6; #3540 |
| Glyph / Kind change | State indication / crossfade | 150 ms; opacity | Latest Kind wins; old glyph inert | U3010c M9; U446 amended |
| Working Glyph / at rest | State indication / turning arc | Existing 960 ms linear cycle; transform | Stop on Kind change, disposal or reduced motion | U446; U3010c/d M9/M10 |
| Other five Kinds, Rail leaf fold, hover, restored state / all | Immediate state / none | 0 | No arrival pulse, shake or timed hover | U446/U405/U112; U3010a |
| Copy control / acknowledged clipboard write | Feedback / own label | 1.5 s label lifetime, instant label replacement | Per-control deadline restarts; reject shows cause; cleanup cancels stale timers | U3010c M8 |

Inventory all remaining App effects during implementation; migrate each under its accepted purpose to a conforming Motion row or delete its timed effect. Do not add unrelated effects. U404's Live line and retired U105 remain removed; the five non-working Kinds remain still at rest. P3 permits no routine-progress alert. Native menus and NSAlert animation are system-owned; third-party editor/Terminal internals are not App-owned effects. M4 governs App-rendered menus/popovers and changes no native menu App seam.

## Copy controls

Read these current `apps/desktop/src/` callers and every additional `writeText` caller before migration; counts in #3790 group surfaces rather than individual buttons:

| Surface | Current file / holder | Required observation |
| --- | --- | --- |
| Order draft title/ask/done | `orders/OrderDrawer.tsx`, `OrderDrawer` | Activate each field independently; only that label changes |
| Pad recovery draft | `pads/Pads.tsx`, `Pads` | Exact clipboard payload and local success/refusal |
| Project header copies (both) | `header/ProjectTab.tsx`, `ProjectTab` | Each conditional caller retains its identity/payload |
| Import failure details | `importer/ImportPanel.tsx`, `ImportPanel` | Copy details without clearing import failure |
| Rail draft | `rail/Rail.tsx`, `Rail` | Copy without sending/restoring the draft |
| Todo history | `todos/TodoHistory.tsx`, `TodoHistory` | Existing JSON payload, local acknowledgement |
| Terminal name rename/recovery | `bubbles/Bubbles.tsx`, `Bubbles` | Instant double-click/native Rename/Escape; selected revision only; local acknowledgement/refusal |
| Todo draft and quick capture recovery | `todos/EditableText.tsx`, `todos/Capture.tsx` | Copy retained input without submitting or changing the draft |
| Shared draft recovery | `drawer/DraftRecovery.tsx`, `DraftRecoveryPanel` | Original revision and credential policy retained |
| Change-note recovery | `changes/NoteBatch.tsx`, `NoteRecovery` | Each form/note/submission/recovered record and aggregate has its own label |
| Published work | `ask/AskBar.tsx`, `Deliverables` | Existing resolved publication payload and availability refusal |
| Context-menu link | `ui/contextMenu.ts`, `linkEntries` / `contextMenu` | Native menu closes normally; originating item's local label shows feedback; no menu reopening or focus trap |

Native context menus dismiss before `contextMenu` dispatches `linkEntries` actions; their copied acknowledgement therefore belongs to the originating visible item's local label, via the existing callback, for 1.5 s. Rail rows, owned Pad/Todo leaves, Shelf Pad/Todo rows and Terminal tabs retain separate helpers. Solid keyed owners dispose removed identities; native actions capture that helper before dismissal, so stale replies cannot address a replacement. Preserve U2694a/U2694c native menus; do not retain/reopen an NSMenu, change its App seam or replace it with a web menu to display feedback.

The shared helper `ui/CopyButton.tsx` owns clipboard acknowledgement, local success deadline, timer cleanup and stale-result protection. It uses the installed `@solid-primitives/scheduled` debounce; a payload or explicit identity change invalidates the old result. Owners supply payload, label and failure sink; content, permissions and focus stay with them. Existing already-confirming copies join this helper rather than retaining a second feedback lifecycle. No save/file operation becomes a clipboard action.

## Lifecycle and ownership

Latest destination wins. Persistent Motion values retain position and velocity for spring retargeting; do not restart at an endpoint or reset velocity to zero. Keys cancel movement and settle visibility/content/focus by next frame. Turning reduced motion on cancels movement/loops by next frame and allows only the 150 ms opacity fade; turning it off never replays settled motion. Its source is one live shared preference subscription/read, replacing scattered media queries and `!important` overrides.

Closure prevents new activation/submission in retained exits immediately. Already-dispatched work receives its authoritative response: P11 consumes only the submitted revision and retains newer/failed drafts with original Project/object/recipient. Project switch, reversal and disposal do not redirect submissions or duplicate RPC/focus/resize. Completion belongs to the current incarnation. Existing `ui/slideLifetime.ts`, `DrawerHost`, `createShelfFrame` and `createSortedList` are inspected before integration; retain their proven ownership responsibilities while replacing their effect engines. Ark remains responsible for interaction/focus; Motion provides animation and layout measurement. No parallel legacy engine or custom spring/FLIP implementation.

M11 permits final layout changes, not interpolation of width/height. Commit centre/reserved width and row structure once, project the previous visual geometry with Motion transforms, and reach the accepted U430/U371 endpoint without per-frame Terminal fits. Tick drawing also uses transform/opacity rather than animating path length or stroke-dashoffset. Existing Token ownership survives U2579a's curve-policy supersession. No caller embeds duration, delay, curve or spring literals.

## Library decision

Verified 2026-10-24 against installed `apps/desktop/package.json`: Solid 1.9.17, Ark Solid 5.39.3 and dnd-kit DOM/Solid 0.5.1/0.5.0; no Motion dependency yet. Solid supplies signals/batching/cleanup, Ark supplies interaction, dnd-kit supplies drag ownership; none is a spring/layout animation engine. The platform supplies WAAPI but not the requested integrated spring/velocity/layout ownership. Keep those responsibilities rather than replacing an interaction primitive.

| Candidate | Primary source and maintenance | Selection / specific gap |
| --- | --- | --- |
| Motion vanilla | [source](https://github.com/motiondivision/motion), [registry](https://registry.npmjs.org/motion), MIT, 14.6.0 released 2026-10-22; [animate](https://motion.dev/docs/animate), [motionValue](https://motion.dev/docs/motion-value), [vanilla layout](https://motion.dev/docs/layout-animations) | Selected by #3790: one engine for tween/spring/velocity/layout. Vanilla `animateLayout` has existed since 14.1.0; no React or custom measured FLIP needed. Solid still owns retained exits: vanilla has no AnimatePresence counterpart. |
| GSAP | [registry](https://registry.npmjs.org/gsap), 3.15.0 released 2026-04-13; [Flip](https://gsap.com/docs/v3/Plugins/Flip/), [license](https://gsap.com/standard-license/) | Maintained layout alternative; adding its ticker/Flip beside the mandated Motion engine violates the one-engine outcome and supplies no missing Solid content ownership. No claim that GSAP lacks layout capability. |
| AutoAnimate | [registry](https://registry.npmjs.org/@formkit%2fauto-animate), MIT, 0.10.0 released 2026-07-10; [Solid integration](https://auto-animate.formkit.com/#usage-solid) | Maintained structural animation alternative; adds another automatic layout owner/engine beside Motion rather than satisfying the one-engine requirement. Not needed because public vanilla Motion layout covers this responsibility. |
| CSS/WAAPI alone | [Web Animations specification](https://drafts.csswg.org/web-animations-1/) | Browser platform retained underneath Motion; alone requires building the spring solver/velocity retarget and layout measurement machinery the work order requires us to reuse. |

Published-export probe: in an isolated temporary directory, `npm install --no-audit --no-fund motion@14.6.0 solid-js@1.9.17`, then import `motion` in Node and inspect `animate`, `animateLayout`, `spring`, `motionValue`: all four are functions. This verifies the published API, not rendered Solid continuity. The required implementation probe renders real Solid rows through `animateLayout`, commits add/remove/nest/reorder changes, interrupts at measured 50%, and records visual geometry/identity/focus. Use Motion's scoped layout API rather than writing the measured FLIP suggested as a fallback in #3790. If a gap reproduces, record its ordinary input and trace on the implementation Issue; do not silently substitute a second engine. Recheck maintenance and built cost in that PR.

## Rendered continuity protocol

Use existing U26/rendered seams, dedicated headless session, fresh profile, dark 1512×950, final nested/owner-grouped `tree-40`, both Shelf modes, one Bubble, menus/popovers and densest failure text. Never attach to a personal browser. Record immutable base/head, seed bytes/hash, action targets, timestamped requested states/action sources, displayed bounding boxes, opacity, spring value/velocity, focus, completion/cancel and Terminal fits. Retain raw failed runs as well as passing runs.

For layers and rows, reverse/retarget when measured displacement first crosses 50%, reverse again at 50% of the return, then interrupt by key. Each normal/reversed segment contains at least two distinct intermediate samples. At the same animation time immediately before/after retarget, position differs by ≤1 CSS px and opacity by ≤0.01. Retargeted spring value and velocity match the pre-retarget Motion value/velocity (report units and sampling resolution); do not infer velocity continuity solely from two positions. Spring bounce ≤0.1 is the configured bound; record observed overshoot and settling time independently. Target presets are 250 ms spring duration, 200 ms layout, 150/100 ms menu, 100 ms press, 150 ms crossfade, 300 ms completion hold; duration observation tolerance is D9's 25%, with action/lifetime deadlines judged separately.

During drag hold, the held row follows the pointer on its ground with no outline; rows make room in proportion to the pointer, and returns, cancels and refusals ease from the drawn place over `--duration-reorder` / `--easing-out` (U3800a). The drop shows its new order at release. Keyboard moves and reduced motion land at once; under reduced motion the held row still follows the pointer. Unrelated geometry stays within 1 CSS px; after drop affected geometry follows M5. Unaffected geometry remains within 1 px; no endpoint snap or stale removal. Keys settle by the next frame with no effect. On live reduced motion, geometry/focus settle next frame and only a 150 ms opacity fade remains; no rotation/translation/scale or completed replay. Scroll and Todo identity survive retarget/refusal.

Capture three normal-speed runs per flow, quarter-speed inspection using animation controls (not longer production Tokens), and reduced-motion variants including live changes. Include every copy caller's acknowledgement/rejection and all Kinds. `just capture U3010b` and `just capture U3010c` retain PNG/video/raw trace/Check readings under `artifacts/ux/<id>/{base,head}/`; never commit images/videos. A missing capture observer is an engineering repair, not permission to claim a pass. D2/D5/D6 pass with failure text visible and no Check regresses, using `docs/design-system.md`, **The checks**, and `apps/desktop/src/testing/checks.ts`, `runChecks`.

The critic compares observed interruption, focus, legibility and overshoot with Motion's [vanilla layout](https://motion.dev/docs/layout-animations) and [spring](https://motion.dev/docs/spring) references and cites concrete frames. This is acceptance of the selected Motion implementation; no further library-adoption approval or ease-out/spring bake-off is required. Chromium proves webview behavior and rendered geometry; it proves no WKWebView FPS. U3010d's cost/native obligations remain below.

## Native performance protocol

U3010d requires actual WKWebView evidence. Pin an isolated Project fixture derived from the final `tree-40` layout: forty Rail nodes, eight open Todos nested to depth three across two owners, four Pads, ten visible working Glyphs and one selected live Terminal. Retain fixture bytes/hash and action targets; use identical bytes for base/head. At 1512×950 in dark, run Terminal output at exactly 64 KiB/s: 64 lines of 128 bytes including CRLF every 125 ms, monotonic sequence numbers, no escape sequences. Retain generated/received byte counts and batch timestamps.

Warm up 10 s, then record 60 s per workload, three alternating base/head pairs on the same Mac, release profile, hardware, viewport, fixed display refresh, power mode and thermal state, without concurrent builds:

1. Layers: every 2 s perform the 50%-displacement pointer open/close/reopen and key interruption sequence, alternating Drawer and Shelf; include reserved and overlay Shelf cases in separately identified runs.
2. Todos: every 2 s cycle insertion, completion/removal, done-fold toggle and pointer reorder, one action per cycle, preserving final owner/nesting contracts. Repeat on restored fixture; do not complete away the workload.
3. Glyphs: all ten working arcs run while the same Terminal load continues; then stop load, settle all motion and observe 30 s idle cleanup. Repeat a reduced-motion run for each workload, toggling during movement at the measured halfway point.

Record source commits, binary hashes, build command/profile, macOS/hardware/WebKit versions, display Hz, power/thermal state, load per CPU, tool/version/settings, fixture hash, exact actions and errors. Baseline is the parent before implementation, not a newly relaxed baseline. For each workload retain raw scheduler intervals and Web Inspector style/layout/paint records, with p50/p95/p99, long-frame count/rate and maximum; report compositor/presentation stages only when the selected native instrument actually exposes them for this WKWebView. [WebKit Timelines](https://webkit.org/web-inspector/timelines-tab/) exposes browser frame work, not proof of physical display presentation. An Instruments trace must identify its actual supported stages; unsupported stages are “unmeasured”, never zero/pass.

Predeclared frame thresholds: let P = 1000 / fixed refresh Hz ms (16.67 at 60 Hz, 8.33 at 120 Hz). For each valid run, scheduling interval p95 ≤1.5P, p99 ≤3P; long interval means >1.5P and at most 5% of intervals; none >50 ms. These gate scheduling only. No metric's paired median regresses >10% (0.001 ms timing resolution floor; long-interval rate floor one sample/N). All three head runs must meet absolute thresholds; never pool away a failing run. Native acceptance uses scheduling evidence only. Presentation remains unmeasured and no displayed-frame claim is made (owner direction, #3013, 2026-10-25). Diagnose style/layout/paint, Terminal fit and main-thread cost before an engine change.

An invalid run (missing metadata/raw stages, changed fixture/load, occluded/napped window, refresh/power change, concurrent build, incomplete action sequence or insufficient instrument resolution for P) is observer error, retained and repeated, never a pass. Apply `docs/perf.md`'s existing load/noise rules: a busy latency comparison is visibly skipped and cannot complete acceptance; hard limits and memory gates still apply. No threshold/baseline relaxation or raised timeout.

| Result | Exit code if automated | Meaning |
| --- | --- | --- |
| Every required scheduling workload and paired comparison valid and passing | 0 | Acceptance evidence complete |
| Valid sample misses budget/continuity or cleanup | 1 | Diagnose and repair, retain failure |
| Invalid run, missing scheduling evidence or unavailable WKWebView observer | 2 | Incomplete evidence; no smoothness claim |

Rule 7 remains cold start <300 ms, keystroke-to-render <16 ms p95, ten idle Agents <150 MB extra RSS, and the existing >10% regression rule. `just perf` measures Daemon work; `just perf-keystroke` measures Terminal echo, neither proves motion FPS. Preserve high-refresh reporting. Native observation is only on the owner's explicit Mac instruction through the existing request path; `ROUNDUP_ALLOW_WINDOW=1` remains restricted exactly as `docs/perf.md` requires. This specification runs no native window or OS input. Linux/Chromium results never substitute for WKWebView or imply 60/120 displayed FPS.

## Historical observation

The pre-Motion U3010b observer recorded continuous CSS retargeting for Drawer/reserved Shelf and immediate key/reduced-motion settlement. That evidence describes the earlier implementation only. It does not demonstrate M3 velocity retention, the new Bubble/menu motion, M5's 200 ms layout, or M10's fade and cannot close the dependent migration. Native WKWebView evidence remains governed by U3010d and the recorder scenarios.

## Implementation slices

M8's shared clipboard acknowledgement merged in #4119. The next slice installs vanilla
Motion 14.6.0. Pointer press feedback (M2) is a platform CSS `scale` transition on
`[data-pressed]`, using the `--scale-press`, `--duration-press` and `--easing-out` Tokens
for bounded controls, with no script animating it; `motion` stays in use for
`ink/KindGlyph.tsx` and `pads/PadRichEditor.tsx`. Full-width Rail and Todo rows keep
indentation, guides and dividers fixed, using their shared instant ink/opacity feedback.
Reduced motion also uses that instant feedback, with no transform or opacity fade.
Tokens resolve at installation and refresh when the live preference changes.
Keys during a held pointer leave its feedback owned by that pointer until release;
keyboard-only activation remains instant. Drag handoff cancels projection before measurement. The platform
and Ark still own activation; feedback dispatches no click and changes no background.
D9 observes browser animation timings as well as CSS declarations and permits only
opacity for its reduced-motion fade exception.

the retired U3010c layout probe is the preliminary rendered Solid probe:
evaluate it with `agent-browser eval --stdin` in a fresh headless Vite harness,
after loading the App/choice fixture so Vite has optimized Motion. It renders a keyed
Solid `For`, inserts/removes, reparents a row into/out of a nested `For`, then reverses
a reorder after half its displacement. It uses scoped `animateLayout`, the existing
200 ms Token and easing; it implements no measurements for animation or FLIP solver.
`artifacts/ux/U3010c/head/solid-layout-frames.json` records actual boxes, opacity,
transforms, focus and interruption timestamps.

The probe exposed the expected ownership boundary: Solid remounts a reparented row;
Motion projects its shared layout id but does not restore focus. Wrapping the existing
focus permission around the synchronous DOM update retains the same focused row id
through nesting and interruption. Insertion/removal also have distinct intermediate
samples; the interrupted reorder starts from the displayed boxes. This establishes
public vanilla API capability, not production row adoption, retained exits, draft
continuity or complete U3010c acceptance. Production `createSortedList` must retain its
existing focus/scroll/mutation owners when its custom FLIP is replaced.

M1/M3–M7/M9–M11 and the full layer/row/copy capture and native scheduling protocols
remain unfinished. Existing CSS/WAAPI effects remain until their respective slices
migrate or delete them; this partial installation is not a completed one-engine claim.
No native or performance acceptance is claimed by the press/layout probe.

The press slice's production build accounting is
`artifacts/ux/U3010d/press-bundle.json`: immutable base/head commits, gzip-9,
entry/eager JS, entry CSS separately, and every lazy JS chunk. Base entry/eager JS is
521,079 bytes; this slice is 544,236, a 23,157-byte migration increase (engine plus
integration/observer code). Both exceed 400,000; budget acceptance remains unmet.
Motion is eager in this slice, with no lazy Motion chunk. This report preserves the
existing performance baselines and makes no native scheduling or presentation claim.

The M11 deletions of the inventory are delivered: the Todo comment entrance
(`todo-comment-in`, with its `data-fresh` marker) and the Order context-bar width and
opacity transitions are removed, so both update instantly. A new comment is still
announced politely once.

M9's Kind crossfade is delivered in `ink/KindGlyph.tsx`: a Kind change on a mounted
Glyph keeps the old mark as an inert, `aria-hidden` sibling and fades the two marks
over the 150 ms `--duration-reduced` preset through Motion `animate` (opacity only,
so reduced motion needs no variant); the latest Kind cancels the running fade and
disposal cancels it. The working arc is migrated to Motion in the subsequent slice below. Rendered Kind
transitions, the M10 single-source collapse and the remaining slices stay open.

M10 preference wiring now shares the App's injected live accessor with `ui/Dialog.tsx`
and `ui/sortable.tsx` through Solid context, including portalled content. Production
Dialogs create no extra subscription, and drag decisions read that same accessor.
Standalone component fixtures without an App retain their existing preference fallback.
`u3010d_app_dialogs_reuse_the_injected_preference_without_another_subscription`
observes the App/fake-App boundary; `u5_a_change_of_the_preference_is_followed`
now verifies both directions and removal of the listener on disposal. The old U5
inline Drawer transition assertion is retired: U3010b owns destination/focus behavior
and its rendered observer owns the reduced-motion appearance.

This wiring is partial M10 delivery. The CSS media layers, live cancellation of drag
effects, unified 150 ms fades, loop shutdown and complete rendered protocol remain
open alongside the remaining migration, bundle-budget repair and scheduling evidence.
`artifacts/ux/U3010d/preference-bundle.json` records production builds at immutable
base `8ef7ee29943ac1e139f7eaaacbb473a566ca07e8` and source head
`05b14b295b4939f020c276718d4c2277357b2b5a`: entry plus eager JS gzip-9 is
415,900 → 415,937 bytes (+37); eager CSS is 26,389 bytes in both. Each build
has 262 lazy JS chunks, all enumerated. Motion remains in the eager entry with no
lazy Motion chunk; its dependency version and engine imports are unchanged. The
original engine-plus-press increment remains in `press-bundle.json`; this delta
measures only preference wiring. Both entries exceed 400,000 bytes. No native
timing or complete reduced-motion pass is claimed here.

The working arc now uses Motion rather than CSS `working-turn`. `--duration-working`
retains the 960 ms constant turn; `--easing-working` and the two glyph crossfade
curves are Tokens. A Kind change snapshots the outgoing arc's displayed transform
before Solid redraws it; that inert mark stays frozen while fading. Disposing a
working mark cancels its loop. Production arcs read the App's existing
`ReducedMotionContext`; isolated fixtures use the existing preference holder.
A live reduced-motion change cancels rotation and fades the static quarter over
`--duration-reduced`, without adding attention or changing Kind. Re-enabling motion
resumes the still-working indication, without replaying a Kind crossfade.

The CSS build now preserves `--duration-reduced` while zeroing other legacy movement
Tokens. This is a prerequisite for M10, not completion of the remaining legacy
preference layers. the retired U3010c glyph probe records the actual App's arc matrices,
mark alignment, opacity and browser animations. Its base/head traces under
`artifacts/ux/U3010c/glyph-engine/` distinguish the previous outgoing arc's continued
rotation from the new frozen phase. All layer/layout/completion adoption, remaining
inventory, full capture and native scheduling obligations remain on #3821.

The glyph slice's immutable production comparison is `docs/perf-motion-glyph.json`:
base `68a6d7d95bb505d8e31382b404cc470ca4ec36f8`, source head
`a9c5214b4ecb48e410fbbecda07e8d8a2ee5f3e9`, gzip-9 entry/eager JS
433,360 → 433,586 bytes (+226). Both builds have 262 lazy JS chunks, all enumerated;
Motion remains eager, with no dependency/engine change or new lazy Motion chunk.
This is incremental glyph integration cost; the original engine/press delta remains
in `press-bundle.json`. The repository startup observer's current 437,814-byte
ceiling passes, but this Issue's 400,000-byte acceptance fails at both revisions.
No performance baseline, native scheduling protocol or presentation claim changes.

M1 keyboard ordering now cancels any running row projection before an Alt+Up/Down
request and suppresses the slide when that order arrives. The shared
`createSortedList` still owns reorder calls, focus permission, refusal and scroll;
its pointer/incoming engine remains pending M5 migration. This is limited to the
Alt ordering path, not completion, nesting or keyboard drag acceptance.

the retired U3010c keyboard-reorder probe records the rendered Shelf action on dark
`tree-40`, 1512×950. Evaluate with `agent-browser eval --stdin` in an isolated
headless harness. The base trace starts two row animations after one reorder;
the head starts none and retains focus on Todo 2 at the final order on the first
sample after acknowledgement. Raw samples and Checks are under
`artifacts/ux/U3010c/keyboard-reorder/`. This is partial M1 evidence, not the full
U3010b/c capture protocol.

The three old U490a geometry tests (`u490a_reorder_motion`,
`u490a_reorder_motion_continues_from_the_screen_when_interrupted`, and
`u490a_reorder_motion_under_reduced_motion_is_one_frame`) all drove Alt ordering.
Their timed key-slide requirement is retired by M1; the eval observer holds its
replacement geometry evidence. `u490a_keyboard_reorders` still proves one call,
final order and focus in both Rail and Shelf. U155 retains refusal/boundary/order
behavior. Pointer/cancel behavior stays in U490a. No behavior test duplicates
those proofs or asserts appearance.

`keyboard-interrupt.eval` starts an authoritative incoming reorder, then interrupts
its running projection with Alt+Up. The retained trace records two effects before
the key and still two total, with every subsequent sampled transform `none`.
The reduced-motion key trace also starts no effects. Refusal keeps the original
order. All automated Checks pass in both refusal captures, but the existing
ReservedLine clips its multiline failure in both base and head; these captures
make no complete visual acceptance claim.

`docs/perf-motion-keyboard.json` compares production base
`a592831a8` and source head `147847b5e`: entry/eager JS gzip-9 is
437,770 → 437,808 bytes (+38), with 262 lazy JS chunks each, all enumerated.
Motion remains eager; its version/imports are unchanged. This is the keyboard
integration delta; the original engine increment remains in `press-bundle.json`.
Both totals exceed 400,000 bytes. CSS is reported separately. Existing rule 7
baselines and native scheduling obligations remain unchanged and unmeasured here.

M1 keyboard nesting also cancels the list owner's running sibling projections before
Tab or Shift+Tab dispatches `todo.setBlockers`. The same cancellation is shared with
Alt ordering; it changes no blocker, drag, focus or refusal ownership. Nesting itself
starts no projection, so this path arms no suppression for a later pointer reorder.
the retired U3010c keyboard-nest probe records a lower-row incoming reorder interrupted
by nesting a different upper row, including the synchronous post-key state. Existing
U3709/U3711 tests retain the mutation/focus/refusal proof; geometry remains a rendered
observation. This does not complete keyboard completion, Motion layout, layer springs,
retirement, the preference/inventory migration or the full capture/performance protocol.

U3787a Rail removal dispatch and Project Undo feedback are instant for pointer and
keyboard. Consequence reads do not animate or delay a reversible removal for
confirmation. Native consent remains for process termination and Worktree disposal;
restoration uses retained data and starts no program. No motion is introduced.

U3787c Rail and Project-tab rename cancellation immediately restores the saved label
and focus to the original row or Project tab, with no motion or rename RPC. Project
rename opens through focused-tab F2, name double-click or native-menu Rename; all
three cancel instantly. The exact edited revision and selection remain in the
existing Project-owned draft holder through navigation and reload. The mounted
Project recovery dialog copies or explicitly discards a selected revision; opening
or closing recovery never submits a rename. Requested Project recovery expands its
failure text immediately so the full retention warning and retry stay visible.

U3787c Terminal-tab rename opens by tab double-click or native context-menu Rename.
Escape captures exact text and selection in the existing Project draft holder, calls
Ark Editable cancellation, and restores the saved name and original tab focus
immediately. The cancelled key never reaches an underlying Escape action, including
when blur follows. No local saved-name write or rename RPC occurs. Selected-revision
recovery uses the same editor and exact incarnation guard; reopening never submits.
Only explicit confirmation or labelled discard settles its chosen revision. Existing
successful Enter, click-away submission and Terminal input ownership remain. No motion
is added; D2/D5/D6/D9 retain their existing Tokens and layout.

U3787c's final mounted inventory (`docs/u3787c-inventory.md`) includes the Shelf
owner-control opening, both changed-file openings and native Rail Rename. These
share the existing immediate selection/navigation/cancellation behavior; no
animation, timer or additional motion owner is introduced by the App observers.

U3787c Shelf name restoration keeps the exact saved caret range after Ark focuses
the input. NameField already owns initial and restored selection, so it disables
Ark’s deferred select-all through `selectOnFocus`. Focus and selection remain
instant, with no motion, layout or Token changes; D2/D5/D6/D9 remain unchanged.

U3787d literal prompt/path/name attributes change no motion or timing. Mentions,
Combobox and editable names pass native writing-assistance props to their actual
editing element; directly owned fields use the same attributes. Typing, selection,
blur, submission and cancellation keep their existing owners and instant feedback.
D2/D5/D6/D9 use the existing Tokens and layout; ordinary Pad prose and Terminal
input retain their editor policy. `docs/u3787d-inventory.md` records the openings.

U3787b Terminal Find menu projection and captured-owner invocation are instant.
Registering, disabling or removing the focused Terminal owner changes menu
availability without moving focus or writing Terminal input. Other editors retain
their own Cmd+F handling. The Find control itself belongs to Z3788a; no motion is added.
D2/D5/D6/D9 keep their existing Tokens and layout.

U3787b Switcher and deletion Undo menu routes use their existing captured command
owners, with instant projection, focus and acknowledgement. Existing Bubble
minimise/close and Agent/Bubble switching keep their established behavior; menu
construction moves no focus. No motion, geometry or Token is added. D2/D5/D6/D9
remain unchanged; native menu rendering is system-owned.

U3787b Terminal font menu actions reuse the pane's instant font update and existing
frame-coalesced refit. Menu projection and target capture move no focus or Terminal
input. Logical aliases and held-key sizing keep their control-owned behavior.
D2/D5/D6 retain the same layout and Tokens; native menu rendering stays system-owned.

U3787b Help and Rail rename use the same captured registration for menu and key.
Opening Help, entering rename and returning focus on Escape are instant, with
no new transition or delayed dispatch. Ark retains Help's dialog focus handling;
Rail retains its existing rename field and draft recovery.

U3787b triage Assign/Move/Complete/Comment menu actions invoke their captured Todo
holder immediately, exactly as the corresponding key does. Menu projection adds
no transition or focus move; existing picker, completion and comment behavior
keeps its motion contract. No Check or Token changes; D2/D5/D6 remain unchanged.

U3787b Todo nesting menu actions invoke the row's captured nesting plan immediately,
through the same holder as Tab/Shift+Tab. Menu projection changes no focus; the
existing M1 nesting cancellation and failure surface remain. No motion, geometry
or Token changes; D2/D5/D6 remain unchanged.

U3787b numbered assignment menu items reuse the existing captured Todo/Agent
assignment immediately. Projection changes no focus and selection uses the same
assignment holder as the digit key. No transition, geometry or Token changes;
D2/D5/D6 remain unchanged.

U3787b focused Todo Open and Rename reuse the existing row callbacks immediately
from either menu or Return/F2. Projection preserves focus; entering the existing
editor and opening its Drawer add no transition or dispatch delay. Existing
Drawer motion and draft recovery remain. No geometry or Token changes; D2/D5/D6
remain unchanged.

U3787b Shelf Pad Open and Rename now invoke their existing callbacks from the
captured menu/key owner. Return/menu Open uses the immediate keyboard Drawer path;
F2/menu Rename opens the existing NameField immediately. Menu projection changes
no focus, layout or Tokens; D2/D5/D6 retain their baseline. Native-menu rendering
stays system-owned, with no new App animation.


U3787b scoped Add Todo menu/key activation reuses the existing instant draft-field
opening and focus. Availability updates immediately on editing, scope change or
list removal. No animation, duration, curve or Token changes.


U3787b native responder menus (#5108, implementation `7dbfb657723376d0d1fde1c8837152e550eb3733`)
use AppKit's immediate validation and dispatch. Projection and menu opening move
no focus and add no delay or animation. Find and Close retain native feedback;
Terminal Find retains its existing registry owner. No Token, geometry or
D2/D5/D6 change; native rendering requires the inventory's macOS observer.

U3787b Project-tab Rename uses its existing instant editor for F2 and the Project
menu. Both invoke the same focused tab holder; projection changes no focus,
geometry, animation or Tokens. D2/D5/D6 retain their baseline; native-menu
appearance still requires macOS observation.

U3787b Pad Bold, Italic and Inline code menu/key actions invoke Milkdown's existing
commands immediately. Capturing the editor/selection and dry-running availability
changes no focus, document or Terminal input. No motion or new timing is introduced.

U3787b Pad Quote, Bullet list, Numbered list and Code block menu/key actions invoke
Milkdown's existing document command immediately through the captured editor
registration. Help and toolbar shortcut hints add no motion; document/selection,
focus and unavailable-owner checks remain synchronous. No effect or duration changes.

The panel's current accent tick pulses to .35 opacity on `--duration-pulse` (1600 ms,
ease-in-out, infinite) and does not animate under `prefers-reduced-motion: reduce`.

A sidebar fold holds the centre at its old edge for one style pass, so it follows the Rail in, and the Terminal is fitted once, at the end.
