# UI: Project tabs and the title share the window bar

Acceptance for #1104. Ids: U449, U450, U451. The user chose one window bar holding the Project tabs and a centred Project / Workstream title, with the Bench's button (WB7) at the trailing end and the queue centred as WB8 says (the user’s decision of 2026-10-18). Builds before #1093's boxed tabs; this specification changes their placement, not their appearance.

Module: the window setup in `apps/desktop/src-tauri` and `apps/desktop/src/header/`. Layout callers (`app/Layout.tsx` and the header, Shelf and overlay rules in `styles.css`) change only as required to put those regions under the bar. No Daemon method or data contract changes. Policy: any App seam command or permission needed for window title, drag or zoom follows the Contract recipe: update every production, fake and real-harness caller in the same PR, name new public identifiers in `GLOSSARY.md`, and obtain independent review. S1 and S9's permission lists may grow only for these window operations; no arbitrary window, socket or program becomes selectable by the webview. Rule 3 still applies to each implementation PR; split native and webview work with a native blocking dependency when needed.

These clauses replace U179's prohibition of Project text outside the strip and its first-run `+`-alone header; U179 and U184's strip ending at the Shelf or `Show work items`; U369's header ending at the Shelf and its full-window-height Shelf; U370's former closed-Shelf button in the header (replaced by WB7's button); and U409's Drawer top and close at window y=0. Their other clauses hold. The overflow edges are U184's (the Issue calls them U185's); U185's Daemon-exit line and `Reopen` remain working below. U440 to U443 apply later within this row without moving it back into a second row.

The journey stage is Understand (`.agents/data/journey.md`): identify the selected Workstream while switching Projects or selecting its Door or Agents. This is title and layout acceptance, not proof of completing the whole journey.

All new rendered observers use 1280×800 and 1600×800. Behavioral assertions retain light and dark coverage, including `u449_long_title_keeps_its_full_name`'s full text and accessible name, without screenshots or Check readings. Captures and design-critic Check readings use dark only. #1236 owns the minimum-width configuration and removal of old narrower checks; this specification adds none. Coordinates below are CSS px in the window's content coordinate system. Box comparisons allow at most 1 px rounding error.

**U449 one row spans the window above every region.** Given the U26 harness with `first-run`, `agents-10`, `tabs-8` and `tree-40`, then:

- **Row.** No separate native title row or second Project-tab row is present; the native buttons and webview strip share one row on macOS. Asserted in `u449_window_configuration_uses_one_title_row` (native setup); actual native placement is the policy observation in U451.
- **Long title.** A title too long for its allocated box has its full text as its accessible name and `title`. Asserted in `u449_long_title_keeps_its_full_name`. Use eight 40-character Project names, a 300-character Workstream name, marks on the second and eighth tabs, rename active, and a failed rename or exited Daemon in separate cases; the failure text and `Reopen` remain visible in their own space below the bar if the strip has no room.
- **Checks.** Moves D2 (type and spacing, `docs/design-system.md:126`), D5 (contrast, `docs/design-system.md:129`) and D6 (targets and states, `docs/design-system.md:130`). The title and bar use existing Tokens only; webview text meets 4.5:1 against its ground and controls keep their 24 px minimum hit height and visible focus in dark. No Check passing on `main` regresses. The design critic judges these Checks, styles and the visible failure in the densest fixture above (AGENTS.md rule 10); `u449_long_title_keeps_its_full_name` proves the full title text.

Observer: `u449_` cases in `apps/desktop/src/header/` use the rendered U26 harness in an isolated headless browser, not jsdom boxes. The native setup case in `apps/desktop/src-tauri` reads the window configuration and setup. Captures and Checks go to `artifacts/ux/U449/` for first run, selected Workstream, overflowing tabs, rename failure, and each Drawer. Policy: retain every U179–U186 behavior; update only the header-text, strip-boundary and top-edge assertions explicitly replaced above in the same implementation PR, naming the changed tests. Boxed-tab style assertions belong to #1093.

**window-bar**: The native App plugin for current-window title writes, drag and zoom. Its permissions are `window-bar:allow-set-window-title`, `window-bar:allow-drag-window` and `window-bar:allow-zoom-window` (U449–U451); none accepts a target window.

**U450 the title follows the open Project and selected Workstream.** Given the App, when the open Project or selected Rail row changes, then:

- **Text.** With no Project open the title is `roundup`. With an open Project and no selected Workstream it is that Project's current name. With a Workstream row, its Door, an Agent nested under that Door, or a Terminal belonging to that Workstream selected, it is `<Project> — <Workstream>` using their current names. Follow the selected row's Workstream ancestry, never the last Workstream clicked or an Agent's name; a Project-root row without a Workstream uses the Project name alone. Asserted in `u450_title_uses_the_selected_rows_workstream`, with one case per row kind and the no-Project and no-Workstream cases.
- **Updates.** Switching tabs or using U186's keys reads that Project's restored selection, renaming the Project or Workstream updates the title after the successful response/event, removing the selected Workstream drops its name, and closing the last Project restores `roundup`. A failed rename keeps the old title and U80's failure visible. A background Project's events never replace the open Project's title. Asserted in `u450_switch_restores_the_projects_title`, `u450_successful_renames_update_the_title`, `u450_removed_selection_has_no_stale_title`, `u450_last_close_restores_roundup`, `u450_failed_rename_keeps_the_title` and `u450_background_events_do_not_change_the_title`.
- **Native title.** The full, untruncated text is also the window's title after each update, including first run. Older in-flight updates cannot overwrite a newer selection. A window-title write failure is surfaced as U80's failure and does not undo the user's selection. Asserted in `u450_full_title_reaches_the_window`, `u450_latest_selection_wins` (complete two pending writes in reverse order), and `u450_window_title_failure_is_visible`; the native title observer in U451 checks the actual Window menu and Mission Control.

Observer: `u450_` in `apps/desktop/src/header/` tests title derivation and changes against the fake App with recorded title writes, failures and delayed responses. The production window adapter gets a test that asserts the full text reaches its native setter: `u450_native_setter_receives_the_full_text` beside that adapter. Policy: the actual native title read-back is the Mac observation in U451; a fake write or `document.title` alone is not native evidence. Policy: selection and tab changes introduce no timer or network round trip before the visible title changes.

**setWindowTitle**: The App seam write (`set_window_title`) of the full native title of the current window (U450); failures are RpcError.

**windowOperations**: The fake App's ordered record of title writes, drag requests and zoom requests (U450/U451).

**windowTitleHandler**: The fake App's optional title-write response, which can reject or hold writes pending (U450).

**U451 the row behaves as a Mac window bar.** Given the App's one row on macOS, then:

- **Traffic lights.** The native close, minimise and zoom buttons are visible and clickable inside the reserved area. Actual buttons are the native policy observation below.
- **Drag and zoom.** A pointer drag on empty row space, including unused space to the right of the title, requests a window drag. A double-click there requests the window's zoom action. Clicking, double-clicking or dragging on a tab, rename field, `+`, overflow edge or any other control does not initiate either window action; a tab-name double-click still renames it (U183). Asserted in `u451_empty_space_requests_drag`, `u451_empty_space_double_click_requests_zoom` and `u451_controls_do_not_drag_or_zoom` against the window adapter, including a double-click on a tab name. Actual movement and zoom are native policy observations.
- **Perf.** Cold start stays below 300 ms (rule 7). `just perf` keeps the Daemon budget (`docs/perf.md:7,10`); it does not measure time to a visible App window. Asserted by `just perf`. Policy: introduce no startup wait for title data; do not claim that the Daemon metric measures native window rendering.

Native observer (policy, only a Mac can produce it). It holds no PR: the implementation PR is ready on the Linux and Chromium tests above, and the user reports what they meet on the Mac (the user's choice of 2026-10-10). When the user asks an agent on their Mac for it, from `main` after the implementation merges, run `pnpm install` and `just app <project-path>`, using a disposable Project with two Workstreams and a second disposable Project. At a window width of at least 1280 px, verify the native buttons share one row with tabs, none overlap, select each Workstream and its Agent, switch Projects, rename the open Project and Workstream; compare the displayed title to the Window menu and Mission Control after each settled update. Open a Todo, Pad and Work order Drawer and repeat the no-coverage check. Drag empty bar space and double-click it to verify window movement and zoom; double-click a tab to verify rename without zoom. Finally close the last Project and verify `roundup` on the bar and in the Window menu and Mission Control. Record pass/fail for each operation in `artifacts/ux/U451/`. A Chromium capture proves only the reserved geometry and requests, never these native outcomes. Read any applicable `macos-latest` check from CI history instead of asking the user to repeat it.

**U6382a the window bar draws no title.** Given the U26 harness with `first-run`, `tabs-8` and a selected Workstream (the owner's choice of 2026-11-06, reversing the drawn title of 2026-10-18), then:

- **Bar.** The bar renders no title element or heading; it holds the window buttons, the Project tabs and WB7's button, and the Project tabs may use the width the title held. Asserted in `u6382a_bar_draws_no_title`.
- **Native title.** The window's title still follows the open Project and Workstream as U450 says. Asserted by `u450_full_title_reaches_the_window`, which stays.
- **Drag and zoom.** Empty bar space drags and zooms as U451 says; the tabs' behaviour (U179–U186) is unchanged.
- **Replaces.** This replaces U449's **Long title** clause and U450's **Title** text drawn in the bar; the implementation PR deletes `u449_long_title_keeps_its_full_name` and every drawn-title assertion (rule 10). Other U449 clauses hold, including the failure text and `Reopen` in their own space below the bar when the strip has no room.
- **Checks.** Moves D2, D5 and D6 as U449 names them; no Check passing on `main` regresses. The design critic judges `just capture U449` in dark with `tabs-8`: no title shows, and the tabs take the bar.

**U6497 the window's parts live in `window/`, and App.tsx hands them its window concerns.** Narrows U449–U451, U3566 and U5502 by placement and ownership only; no visible behaviour changes. Work order #6497. Given `apps/desktop/src/`, then:

- **Place.** `app/Layout.tsx`, `FirstRun.tsx` (+css), `ProjectOpening.tsx` (+css), `Reopen.tsx`, `StorageRecovery.tsx`, `nativeOpen.tsx`, `linkRoute.ts`, `projectLink.ts`, `dropTargets.ts` and `menuBar.ts` are in `window/` with their tests (`projectLink.ts` is at `src/`, where `ui/` and `window/` both reach it, and `EmptyRail` moves to `rail/`, so neither adds a pair), no file at an old path re-exports a moved one, and `app/` imports nothing from `state/`. Asserted by `pnpm lint:cycles` (the directory mode of `packages/lint/cycles.mjs`): it fails a new two-way directory pair, today's pairs are a baseline that only shrinks, and the `app`↔`state` pair is gone from it; the desktop type check proves every importer. Policy: no lint exemption covers a new pair.
- **Focus.** `window/focus.ts` owns window focus and visibility (`makeEventListener` and `createEventSignal` from `@solid-primitives/event-listener`), replacing App.tsx's `focus`, `blur`, `visibilitychange` and `focusin` listeners; a component listens through them, and a bare `addEventListener` keeps a `// listener-owner: <why>` line. The `pointerdown` listener stays in the capture phase. Test: `u3566_the_menu_focus_state_survives_a_click`, at the mounted App: the focus state the native menu reads (`menu`, U3566) holds after a `pointerdown` on the page.
- **Menu.** `window/menuBar.ts` owns the Project menu items (their group in row data), one `undoAction` that the key and the menu both run, and the writer of the menu bar (U5502), where the latest menu wins. Test: `u450_the_latest_menu_write_wins`, which makes two writes in sequence with the first reply held and asserts the native menu ends as the second. U449, U450, U451 (window bar), U3566 and U5502's existing observers move with their files and keep passing.

Policy: `@solid-primitives/event-listener` (installed) is the reuse; `@solid-primitives/page-visibility` and `@solid-primitives/active-element` are rejected for entry-chunk bytes (rule 7) over what `createEventSignal` already does. No RPC, App seam command, Token or copy changes; the change moves files and rewrites their importers in one PR (rule 3 as amended).

## The approved bar (WB1–WB9)

Acceptance for #12286. The owner tried a live draft beside the App of 2026-12-24 and approved it ("Approved, file the Issue"); the pictures, tables and patch in that Issue (first comment, `<!-- window-bar-approved:patch -->`) are the approved look, and where they differ the patch wins. The approved look wins over any older scenario, design Check or taste rule, including U179, U184, U440, U441, U443, U2231 to U2234, U6387a and U6544a, which `scenarios/project-tabs.md`, `ui-project-tab-box.md` and `ui-zed-tabs.md` point back here. U442 (the line under the bar) stays. Module: `apps/desktop/src/header/` and `apps/desktop/src/rail/`; no dependency, Token, RPC method or App seam command is added. Moves D2, D5 and D6 at 1512×950 dark; captures and design-critic readings are dark only (`just capture`). Observer: rendered `wb_` cases in an isolated headless browser, with roles, names, order, call counts and held items asserted; layout, spacing, colour and exact copy belong to the design critic against the Issue's pictures. Words in backticks below are the App's labels.

**WB1 the tabs and the strip's edges have the approved look.** Given the strip with one, four and many Projects, then:

- **Tab.** 28 px high, corners `--radius-control`, 2 px between tabs. The open tab has fill `--gray-4`, name `--text` and no side lines; a hovered or key-focused tab has fill `--hover`, name `--text` and shows its ×; other tabs have name `--grey` and no fill. The line under the bar stays (U442).
- **Width.** The name plus a 16 px mark slot, 4 px, a 20 px ×, 4 px. It never changes with open, hover, focus or a mark (U6387a, U6544a). When tabs do not fit they share the strip's own column, not the empty bar beside it; a name over 8 characters shrinks to at least 10ch and keeps its last letters after `…`, a shorter one never shrinks.
- **Mark.** A 6 px dot in the same tones, centred in the slot left of the name on its centre line. The name comes first in the DOM, so a tab's accessible name still starts with the Project's name, and a click on a mark goes to its cause.
- **×.** Icon `x`, 20×20, 4 px corners, its own `--hover` fill, shown on the open, hovered or focused tab.
- **Rename.** The name does not move; the frame has the tab's box with 6 px corners.
- **Plus.** Icon `plus`, 28×28, 6 px corners, 4 px after the last tab, `--hover` fill; `Open Project` stays its name.
- **Edges.** At each end that hides something, a fade of `--space-5` over whatever is there, the open tab too, growing with the hidden pixels (5 px hidden fades 5 px). A mark hidden past an edge shows icon `left` or `right`, one 6 px dot in its tone and the count when over 1, arrow and count `--grey`. Scrolling a tab into view stops `--space-5` from the edge, clear of the fade.
- **Replaces.** The look clauses of U179, U184, U440, U441, U443, U6387a and U6544a; U449 points here. Terminal tabs keep the flat tab (U2231 to U2234, component `FlatTab`); only Project tabs follow this clause. Opening rename still does not select the tab (U2234).

Tests (`wb1_`): the sizes and fills by computed style on the states above, the width equal across open, hover, focus and mark, shrink and the kept last letters, DOM order and accessible name, the fade's length for 5 px and for a whole tab hidden, the edge marks' icon, dot and count, the scroll stop, and rename without the name moving.

**WB2 the queue is one group and holds its item while the user is in it.** Given the queue, centred in the bar as WB8 says, then it is one `role="group"` named `Queue`, 28 px high, 6 px corners, fill `--gray-4`, in the UI font, at one width whatever it says (40ch + 24 px, up to 48ch). Left to right: Kind glyph, name, what it asks, `Quick` or `Deep`, `‹`, `1 of 4`, `›`, the clock (`Move to Later`), the check (`Mark done`).

- **Words.** The name is weight 500, `--text`, cut with `…` only after the ask is gone; what it asks is the text the waiting list shows for that item, `--grey`, and shrinks first; the Weight is `--text-small`, `--grey`.
- **Place.** `1 of 4`, and a click on it still opens the list. One item shows no arrows and no count. The count includes waiting Terminals; the arrows walk only Agents, use icons `left` and `right`, dim at 0.5 and are inert at the first and last.
- **Actions.** `Move to Later`, then `Mark done` at the far end; with nothing to mark done the check is dim and inert. Only Terminals waiting shows just the count that opens the list, as wide as its text, and one Terminal also its glyph. Nothing waiting shows nothing.
- **Held.** While the pointer or focus is in the group, a new ask never replaces the one shown; only the count changes. Selecting another waiting Agent, in the Rail or by the arrows, still shows that one. When both leave, the group shows what its usual order gives.
- **Owner of entry.** #12272 owns when an item enters and leaves the queue, whichever merges first; an item it clears without `Mark done` leaves with no green check and no `All clear`.
- **Replaces.** The parts, order, arrows and count of NQB1, NQB2 and NJ1; what each control does stays.

Tests (`wb2_`): role and name, the order of the controls, the counts with Terminals, one item and Terminals only, the dim and inert ends, the held item with a new ask and with a selection, and an item cleared elsewhere leaving without the check.

**WB3 `Mark done` shows the check, ignores a second press, and ends in `All clear`.** Given the queue of WB2, then:

- **Check.** When the item leaves the queue its glyph turns to a green (`--green`) `check` and the old words stay for 70% of 420 ms, then the words of the item the usual order shows next come in. When nothing left the queue no check shows, and a later leave by itself shows none either.
- **Second press.** A second `Mark done` during the check does nothing; `Move to Later` during it acts on the next item.
- **Last.** Marking the last item done shows a green `check` and `All clear` for 1500 ms, then nothing, or the count when Terminals still wait. A new ask ends it at once.

Tests (`wb3_`): the check on the leaving item, the second press leaving one call, `Move to Later` during the check acting on the next item, no check when nothing left, `All clear` for 1500 ms on a fake clock then nothing, the count with Terminals, and a new ask ending it.

Amended by ACT1 (`scenarios/ui-actions-that-act.md`): WB4's `Pick up N stopped Agents` and `Call it a day for N Agents` count only the Agents the call starts or asks, and hide at zero.

**WB4 the Project tab's menu has the approved items, order, counts and omissions.** Given a Project tab, then its menu stays the native menu and opens by right-click, `⇧F10` or the Menu key on a focused tab. Labels are sentence case; `|` is a separator, and the order comes from the `groups` list in `apps/desktop/src/ui/contextMenu.ts`:

`Open directory`, `Open in editor`, `Copy link` | `Rename` F2, `Alerts` ▸, `Project settings` | `Pick up 2 stopped Agents`, `Call it a day for 6 Agents` | `Close` ⌫, `Close others`, `Close to the left`, `Close to the right`

- **Items.** `Open directory` opens the folder in Finder, `Open in editor` in the user's editor, `Project settings` opens that Project's Settings page. The two Agent items are today's actions with the count (`1 Agent` for one), with their own ids `pick-up-all` and `call-it-a-day-all`, left out at zero, with their separator when both are out. `Close others`, `to the left` and `to the right` are today's actions, still asking first when Agents work there, and left out when no tab matches. Rename, Alerts and Close are unchanged. An action that fails shows the App's usual failure line.
- **Order.** Whichever of this work and the Rail row's menu merges second keeps this menu's order.
- **Replaces.** The Project tab row of `scenarios/ui-native-menus.md` and PU10's items, words and order.

Tests (`wb4_`): the item ids and labels in order for live, stopped and no Agents and for the first and last tab, the counts including one, the omissions and separators, the same menu by right-click and by key, and the failure line.

**WB5 `Copy link` copies the Project's link, and the link opens the Project.** Given a Project tab, then:

- **Copy.** `Copy link` copies `roundup://project?project=<projectKey>` and shows a green `check` in that tab's mark slot for 1500 ms, then the mark returns; a failed copy shows no check and the App's usual failure line. `Copy Project metadata` stays retired.
- **Open.** Opening that link selects the Project's tab and closes Settings, the App's or the Project's; an open tab whose Project has exited is selected too. A closed but recent Project gets the offer `<name> is not open.` with its open button; an unknown key gets `The Project <key> is not open.`
- **Form.** It has no `<id>`, the App alone handles it, and it is never sent to `link.read` (LK1, PL1, PL2).

Tests (`wb5_`): the copied text and the check's start and end, a failed copy, the link selecting a running, an exited and a Settings-covered Project, the offer for a closed Project, the refusal for an unknown key, and no `link.read` call.

**WB6 the motion table, its interruptions and reduced motion.** All curves are `--easing-out`; only `transform` and `opacity` move. Opening a tab and walking the queue by key are instant (M1). Closing a tab, adding one and `Mark done` move the same by key and by pointer; these three are the named exceptions to M1.

| When | What moves | Time |
|---|---|---|
| Another tab opened by the pointer | the open fill slides and stretches from the old tab to the new one | `--duration-reorder` |
| A tab closes | the tabs after it and the plus slide into the gap | `--duration-layout` |
| A tab is added | it fades in | `--duration-key` |
| The queue shows another item after a pointer | new words come 8 px from the side walked to (from the right with no arrow) and fade in, the old go 8 px the other way and fade out | in `--duration-key`, out `--duration-press` |
| `Mark done` | the check of WB3, then the next item's words come in from the right | `--duration-tick`, then `--duration-key` |
| The last one marked done | `All clear`, fading over the last 12% | `--duration-copy` |

- **Interrupted.** A second click takes over at once; the fill and the closing tabs start from where they are drawn, never from their old rest place.
- **Reduced motion.** Nothing travels; the fill and the closing gap jump, and words only fade (M10).
- **Engine.** The browser's `element.animate` or the Motion library, named in the PR's `Reuse:`; what moves, the times and the interruptions stay the same. Drag to reorder is unchanged.
- **Replaces.** `docs/motion.md` M1's tab-switch wording and its inventory gain these rows; M10 gains the two jumps.

Tests (`wb6_`): the animated properties, durations and easing per row, instant by key, the fill's start from its drawn place on a second click, and under reduced motion no transform and the two jumps.

**WB7 the button opens and closes the Bench by pointer and key.** Acceptance for #12426. The owner tried a live draft beside the App of 2026-12-24 and approved it ("Approved, file the Issue"); the pictures, tables and patch in that Issue (first comment, `<!-- dock-button-approved:patch -->`) are the approved look, and where they differ the patch wins, and all of it wins over any older scenario, design Check or taste rule. Narrows U370, U373 and U6224. Given the App, then one button sits at the far right of the bar, 28×28, 6 px corners (`--radius-control`), 8 px from the window's right edge, in the same place open, closed, peeking, full screen and at every width, with icon `panel-right` at 16 px, the same open and closed, no fill at rest and `--hover` under the pointer.

- **Names.** Closed: `Open the Bench`, or `Open the Bench: 1 Pad needs you`, `Open the Bench: 3 Pads need you`; the tooltip adds the `⌘K B` chip. Open: `Close the Bench`, no chip, since `⌘K B` walks the Bench's sizes before it closes it. The tooltip is under the button with right edges in line, so it never covers the queue; `Tip` gains `below`. While the Bench is open two controls are named `Close the Bench` (this button and the Bench's ×); a test names which.
- **Dot.** A 6 px dot in the needs-you tone with a thin ring in the bar's colour, over the icon's top right corner, shows while the Bench is closed and a Pad of the open Project needs the user (`pad.need`). Nothing shifts when it comes or goes.
- **Use.** Click, Enter and Space open or close the Bench as U370 says, with its motion and focus return, and send only what U370 sends. With the dot showing it opens on Pads, otherwise on the last tab. `aria-expanded` follows the Bench. A press of the button with the Bench closed, then another that closes it, leaves focus on the button, as U370's return to prior focus says (`wb7_focus_returns_to_the_button_after_close`, in `apps/desktop/src/shelf/wb7_button.test.tsx`).
- **Edges.** With no Project, or a Project that cannot connect, the button stays, with no dot, and opens the Bench as U373 says. Settings covering the window makes it inert like the rest of the bar. Dragging the empty bar moves the window and a double click zooms it, beside the queue and the button.
- **Unchanged.** Todos and Pads and their counts stay as tabs inside the open Bench with its Maximise and ×; the edge peek and `⌘K B` work as today. No bottom-panel icon is added.
- **Checks.** Moves D2, D5 and D6 at 1512×950 dark; `just capture` shows the Bench closed with a Pad waiting, open, nothing waiting, 14 Projects and a message, each matching the Issue's pictures. Policy: the design critic judges the look.

Tests (`wb7_`): the names and counts of Pads for each state, the dot's presence (not its look), the first tab opened with and without it, focus return, `aria-expanded`, the calls sent, the button with no Project and with a failed connection, and the two `Close the Bench` controls looked up apart.

**WB8 the queue keeps its place through every tab, ask, count, message and Bench change.** Acceptance for #12426. Replaces WB2's and NJ1's "free end of the bar" place. The queue is centred between the point 480 px after the window buttons' space (about four tabs) and WB7's button; only the window's width moves it.

| Window | Queue's left and right edge | Button's left and right edge |
|---|---|---|
| 1280 (the narrowest) | 730, 1120 | 1242, 1270 |
| 1512 | 846, 1236 | 1474, 1502 |
| 1920 | 1050, 1440 | 1882, 1910 |

- **Holds still.** These hold with 1, 4, 7 and 14 tabs, with the Bench open or closed, and whatever the queue says; a tab opening or closing never slides it. A font change may move it a few pixels, the same in every state.
- **Tabs grow** up to 16 px before the queue, then shrink and scroll as WB1 says.
- **Nothing waits:** the queue's place stays empty and the tabs do not take it. A queue narrower than its place (only Terminals waiting, `All clear`) is centred in the same place.
- **A passing message** (`.notice-line`) sits 16 px left of the queue, as wide as its words, up to 40ch (WB9); where the tabs leave less, it covers the last tabs and the plus until it goes, and moves nothing.
- **Looks.** The queue's look, parts, order and motion stay as WB2, WB3 and WB6 say; the Project tabs stay as WB1 says.

Tests (`wb8_`): the queue's box is the same at 1, 4, 7 and 14 tabs, Bench open and closed, and across asks and counts, at 1280 and 1512 in the rendered headless browser (1 px error; the table's numbers are the design critic's), and the message leaves every other box where it was. Policy: the design critic judges the place and look against the Issue's pictures.

**WB9 the passing message is one pill beside the queue.** Acceptance for #12574. The owner tried a live draft beside the App of 2026-12-25 and approved it ("B: the grey drains"); the pictures, tables and patch in that Issue (first comment, `<!-- passing-message-approved:patch -->`) are the approved look, and where they differ the patch wins, and all of it wins over any older scenario, design Check or taste rule. Narrows WB8's message, U411, U3790, U3792, U3793, U7059, U8910a, U9657a, U9657b and UNL1 as their amendments say. Given a passing message, then it is one pill beside the queue, not a card squeezed into the bar.

- **Box.** 28 px high (`--control`), 6 px corners (`--radius-control`), the queue's fill (`--bar-fill`), 2 px padding, no Project tint; as wide as its words, 40ch (324 px) at most. Its right edge is 16 px left of the queue and its top level with the queue's; it covers the last tabs only where it sits, over the bar's own ground. At 1512 wide `Cleared "Invoice Export"` runs from 586 px to 831 px, 5 px from the top, with the queue at 847 px.
- **Text.** 13 px UI font on a 24 px line, one family in every part (buttons included). A name is medium weight in `--text`; what happened is `--grey`. Cut words take one line with an ellipsis; on an error the full text shows in a tooltip below; a name keeps at most 60% of the row.
- **Order.** Mark, words, button, bug icon, `+N`, cross. Each button is 24 px high with 4 px corners (`--radius-chip`). The cross is always last and in the same place on every kind.
- **Kinds.**

| Kind | Mark | Words | Buttons before the cross |
|---|---|---|---|
| Cleared one Agent | none | `Cleared "Invoice Export"` | Undo |
| Cleared many | none | `Cleared 7 Agents` | Undo |
| Cleared, some kept | none | `Cleared 2 Agents, kept 1 asking you` | Undo |
| Deleted a Todo or Pad | none | `Deleted "Launch Notes"`, as U9657a says | Undo |
| Notice from an Agent | the Agent's own mark | **Invoice Export** Changed Todo "…" | none; the words open its target, as today |
| Update ready | the grey check | **roundup 0.42.0** is ready | none |
| Error from a view | the queue's red mark | the error's own words | Retry when it has one, then the bug icon |
| Error in a file | the queue's red mark | **roundup.toml** line 12: … | the bug icon |

- **Buttons.** Undo and Retry have a filled shape (`--hover`, `--gray-6` under the pointer or with the keyboard on them). Undo's tooltip adds the `⌘Z` chip; ⌘Z works as today and no `⌘Z` or warning Glyph shows in the pill. The bug icon replaces the word `Report…` and keeps that accessible name. The cross replaces the word `Dismiss` on errors and keeps the name `Dismiss` there; on every other kind it is named `Close`. `Agent needs you` is drawn so its look is settled; no event raises it and this work adds none.
- **States.** The time left is a `--hover` fill over the whole pill behind the words, draining right to left over 5 s, or 10 s for an error, `aria-hidden`. The pointer resting on the pill stops the time and the fill, which go on from where they were. It fades in and moves down 4 px in 200 ms; it fades out and moves up 4 px in 150 ms. A newer message replaces it with the new pill solid at once and only its words fading in, so there is no gap or blink. Under reduced motion it comes, goes and is replaced at once and the fill drops in five steps.
- **More waiting.** `+3` sits inside the pill before the cross, with the tooltip `Show 3 more`; pressed, it opens the rest: all messages at the full 40ch, 8 px apart, newest at the top in the same place, words in full on as many lines as they need, each with the elevation shadow. `+3` stays filled; pressed again it folds the rest.
- **Keyboard.** Tab reaches the button, the bug icon, `+N`, then the cross; the one with focus takes the hover fill. No message takes focus by itself.
- **Undo pressed.** The message leaves at once and nothing replaces it; if the undo fails, the failure takes its place for 10 s.
- **Unchanged.** Which events show a message, its sound, its 5 s and 10 s, its place, the queue, the Project tabs and the Bench button; U410's events, UNL2a's times, UNL2b's focus and one undo per deletion (U9657b).
- **Checks.** Moves D2, D5 and D6 at 1512×950 dark; `just capture` shows each kind and each state, and the design critic judges them against the Issue's pictures.

Tests (`wb9_`): `wb9_every_message_fits_the_bar` in a rendered WebKit test, each kind in the bar beside the queue at 1280 and 1512, asserting the message and the queue share top and height (1 px error), no button or word box is cut by the pill except words that end in an ellipsis, at most 8 px is empty after the cross, an error with Retry gives its words at least 150 px, and every shown part computes to one font family; it fails on today's code. In jsdom: the words, order and accessible names per kind, the tooltips (`Show N more`, Undo's `⌘Z` chip), the pause on the pointer, Tab order, Undo leaving at once and a failed undo's 10 s failure, and `wb9_reduced_motion_drops_the_fill_in_five_steps`.
