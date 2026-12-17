# UI: finished shared form controls

Module: `apps/desktop` (webview). Work Issue: #4382. Journey stages: Enter (Project settings) and Intervene (App settings and work assignment). This is implementation acceptance; this specification alone changes no rendered control (policy).

## Direction and boundaries

Policy: keep Solid, Ark and the thin shared wrappers required by `docs/adr/0009-app-component-layer.md`, heading “The App component layer”. Use the Kobalte documentation demos as the appearance reference, translated into App Tokens, rather than adopting Kobalte or copying its literal colours and sizes. References: [text field](https://kobalte.dev/docs/core/components/text-field/), [Select](https://kobalte.dev/docs/core/components/select/), [Combobox](https://kobalte.dev/docs/core/components/combobox/), [Checkbox](https://kobalte.dev/docs/core/components/checkbox/), [Switch](https://kobalte.dev/docs/core/components/switch/), [Radio group](https://kobalte.dev/docs/core/components/radio-group/) and [Slider](https://kobalte.dev/docs/core/components/slider/).

Policy: the owner's 2026-10-27 direction in #4382 supersedes U3528's no-ring requirement and the no-box taste rule only for the form controls below. Their frames and focus rings are required. Unrelated buttons, tabs, rows and dialogs retain U3528; U4685a/b in `scenarios/ui-pointer-focus.md` separately require region indicators for Terminal, Rail, Shelf and Drawer; transient pressed backgrounds remain forbidden. The dark-and-light comparison below is a specific exception to U3725/U3725a and the harness's dark-only capture rule; other captures remain dark. Update the applicable design documentation and style enforcement during implementation so these exceptions are represented without weakening unrelated Checks.

Policy: one shared style per control lives under `apps/desktop/src/ui/`; Tokens remain in `apps/desktop/src/tokens.css`. Audit callers across the App, including App settings, Project settings, Import and the Delegate board, and remove their local control-paint overrides. Screens may arrange fields and supply labels, values, descriptions and errors; frame, padding, placeholder, focus, indicator, disabled and invalid paint belong to the shared control. Include `Field`, textarea, `Form` field composition and existing numeric inputs in that audit. Record the caller inventory and any engineering remainder on #4382, never in a scenario Work table. No new settings, RPC, App seam command, domain term or animation is commissioned.

## Acceptance

**U4382a form controls share a finished frame and state language.** Given the App at 1512×950 with App settings and Project settings available, when the user opens each page, focuses and edits its fields, opens each choice popover and changes its choices, then the following visual policy holds in dark and light. The design critic judges every row against its linked Kobalte demo; these are visual observations, not computed-style, layout or exact-copy tests.

| Control | Required appearance (policy) |
| --- | --- |
| Text field and textarea | A visible 1 CSS px border encloses the field, with Token inner padding, a distinct placeholder tone and a grey focus ring (the --disabled Token, 3:1 against its ground), never the accent (owner, 2026-12-11: "the orange focused input is too annoying remove it", then "make the ask focus border a thin grey instead, still visible but not orange"). A visible label sits above; supplied description or validation error sits below and remains readable. Text and caret are not clipped. |
| Select and Combobox picker | The trigger uses the text field's frame and keeps the accent focus ring (it has no caret), with a trailing chevron. The anchored listbox popover has a visibly highlighted row and a check on the chosen row; highlight and chosen value remain distinguishable when they are different rows. The Combobox search field uses the shared field treatment, including its thin grey focus ring. Existing command/search Combobox uses retain their actions rather than gaining a fictitious selected value. |
| Checkbox | A framed box, with a check when checked, a dash when indeterminate, and neither mark when unchecked; the label sits beside it. A circle or filled dot does not substitute for the box/check. |
| Switch | A visible track and separate thumb, with distinct on/off track colours and thumb positions; the label sits beside it. A checkbox or text glyph does not substitute for track and thumb. |
| Existing Radio group | Framed radio marks, a visible selected mark and the same focus language, with labels beside the choices. |
| Slider, wherever the App uses one | A visible track and thumb, distinguishable current value and the same focus language. If the implementation inventory finds no App slider, record that fact on #4382; this work adds no slider setting or unused primitive. |
| Every control above | Enabled, disabled, invalid and focused-invalid presentations are distinguishable. Disabled controls keep a readable label and value but do not present as enabled. Invalid controls expose a visible error cue and supplied error text, not colour alone. Focus rings remain visible against their touching grounds in both schemes, including invalid controls; focus and validation do not move neighbouring content. |

Policy: extend the existing Ark wrappers only as needed to expose their indicator, thumb, indeterminate, disabled and invalid parts/states. Ark owns keyboard, pointer, focus, labeling and validation semantics; retain the App's existing controlled-value acknowledgement and focus-return permissions. Reuse the installed Ark components and platform field semantics first; any new machinery still needs AGENTS.md rule 9 evidence. Shared styling applies to production callers, not just a demonstration fixture.

Behavioral then-clauses and observers:

- Given each enabled shared control, when the user edits text, toggles by pointer or Space, selects a radio with arrows, or opens a picker, filters, navigates and selects with the keyboard, then the same chosen value and callback/RPC identity and count as before reach its caller. Escape dismisses the picker and returns focus according to its existing permission; it does not submit the surrounding form. Test: planned parameterized `u4382a_shared_controls_keep_ark_interactions` in `apps/desktop/src/ui/`, covering only behavior not already asserted by the unchanged existing tests below. Test slider keys and pointer value changes only if a production slider exists.
- Given disabled controls and enabled invalid fields, when the user attempts pointer/keyboard activation or corrects invalid input, then disabled controls emit no value-change call, while invalid fields remain editable and expose their associated error through Ark's accessible relationships. Checkbox indeterminate state is exposed accessibly and activation reaches the caller once. Test: planned `u4382a_disabled_invalid_and_indeterminate_semantics` in `apps/desktop/src/ui/`; parameterize the control types rather than asserting paint. A fixture may supply states that no current settings value can naturally reach, without inventing production validation rules.
- Given an unfinished settings field, when the user closes and reopens settings or reloads, then its exact unsubmitted value is retained without applying it. Existing test: `u3806_unsubmitted_fields_survive_close_and_reload_without_applying` in `apps/desktop/src/settings/u3806_preferences.test.tsx`, unchanged. Controlled Switch acknowledgement and disabled pointer behavior remain asserted by `u3310_pointer_requests_one_change_and_waits_for_the_caller_from_%s` and `u3310_disabled_pointer_invokes_nothing` in `apps/desktop/src/ui/u3310_switch.test.tsx`, unchanged; keyboard reachability remains asserted by `u3310_the_switch_is_a_labelled_keyboard_reachable_switch` in `apps/desktop/src/ui/u3310_browser.test.ts`, unchanged.

Policy: existing behavior tests keep passing unchanged. Add only uncovered behavior assertions; when a test file must change, apply AGENTS.md rule 10 and identify the surviving proof for every cut. No test is added for colour, geometry, copy, ring presence or the text of this specification.

## Rendered observer and gates

Policy: implementation uses an isolated headless agent-browser session and fresh test profile against the existing App harness. Never attach to the user's browser or desktop. Use 1512×950 and matched base/head renderer, pixel ratio, seed and state; record immutable SHAs. Start from `tree-40`, open App settings and Project settings, and capture their resting and keyboard-focused controls, each open picker with a highlighted row different from the chosen row, and visible validation feedback. Include a failed call with its failure text visible on the densest seed. Also inspect Import and the Delegate board so local overrides cannot hide a shared-style regression.

Policy: compare base and PR head side by side for App settings and Project settings in both dark and light, alongside the corresponding Kobalte demos. Supplement those real pages with a rendered fixture of the actual shared wrappers for any missing control/state, including checkbox indeterminate and every control's disabled, invalid and focused-invalid state. Fixture evidence supplements, never replaces, the settings pages. The critic records pass/fail for each appearance-table row and state, naming the control, page/fixture and scheme on failure; “looks finished” alone is not a result.

Policy: run `just capture U4382a` for the dark captures and take the explicitly commissioned light comparisons through the same isolated observer. Leave base/head screenshots, interaction recordings and Check readings under `artifacts/ux/U4382a/`, with scheme and state in filenames, following `.agents/data/harness.md`, heading “Captures”, except for this named light exception. Never commit images or videos. This specification-only PR requires no rendered capture. The observer proves Chromium/webview appearance and behavior; the user reports what they meet on the Mac.

Policy: applicable Principle gates are P3 (does styling introduce an interruption?) and P11 (does changing a field or focus path lose unfinished input?). Observe settings editing and picker dismissal without routine attention, and exact draft retention through the named tests. No Daemon, vendor or native behavior change is claimed.

Numbered Checks on main, all preserved except the explicitly superseded form no-ring/no-box paint:

1. D2: Token type and spacing; `docs/design-system.md`, heading “The checks”; `apps/desktop/src/testing/checks.ts`, function `d2`.
2. D5: readable text, labels, errors and indicators; `docs/design-system.md`, heading “The checks”; `apps/desktop/src/testing/checks.ts`, function `d5`. The critic also judges form focus-ring contrast of at least 3:1 against touching grounds.
3. D6: reachable controls and targets; `docs/design-system.md`, heading “The checks”; `apps/desktop/src/testing/checks.ts`, function `d6`. Form focus-ring presence is now required, not a regression.
4. D9: Token and style enforcement; `scenarios/ui-visual.md`, heading “U130 Token ownership and lint extension (D9)”; `apps/desktop/src/testing/checks.ts`, function `d9`. No raw look literals outside Tokens, `!important`, synthetic events or DOM clones are introduced.

Policy: no other Check passing on main regresses. Specification validation runs `loop/rules.sh vocab` and `loop/rules.sh scenario-ids`; record each failing command on #4382 in a separate row with its exit code and failure, and record passing results there too. Implementation runs `just ready` and the tests reached by changed files, with CI judging the push.

## Every text field wears the frame

Acceptance for #6545. Specification only; the implementation is built from the Issue once these scenarios are on `main`. Progress and engineering questions belong on the Issue. Extends U4382a: its text field row now holds for every text field in the App, not only the settings pages.

**U6545a Every text field wears the shared frame.** Given the App at 1512×950, when the user presses Cmd+Shift+N (`agent.new-with-prompt`) on a Rail with rows and on an empty Rail, and opens the Rail row's rename field, then the Task field and the rename field show the same border, ground, radius, padding and type, those of `ui/Field.css`. A text field that edits in place (a tab, row or title rename) wears the frame's inline form, one shared class in `ui/Field.css`, not CSS of its own. Typing, Enter, Escape and focus return act as before. The implementation first re-runs the audit with a grep over `apps/desktop/src` and fixes every text field it finds without the frame.

Observer: the design critic judges the rendered fields against D2, D5 and D6 (policy); no test checks looks (rule 10). Existing behaviour tests for the Task field and the renames stay unchanged and pass (policy).

**U6545c A check fails CI on a text field without the frame.** Given a source file under `apps/desktop/src`, when `pnpm lint` runs, then an `<input>`, a `<textarea>` or a `contenteditable` element that is neither `Field.Input`, `Field.Textarea` nor carries the shared field class fails with the file and line. Fixtures, test harnesses and non-text inputs (checkbox, radio, switch, number) are outside it. Any other exception sits in the check's source with its reason, and the check reports zero bare fields on `main`.

Observer: `u6545c_a_bare_text_field_fails_the_check` in `packages/lint/` runs the check on its own fixture: a bare `<textarea>` fails and a `Field.Input` passes (the check is static, so this test starts no browser).

**U6545b A new Workstream is named `Workstream`, numbered.** Given the Rail's root rows, when the user creates a Workstream, then it is named `Workstream`, and with `Workstream` taken `Workstream 2`, then `Workstream 3`: the first free name among the Rail's root rows (U167). It keeps that name until its task names it (U6380b). A Workstream named `New Workstream` or `New Workstream 2`, stored before this change, still counts as a placeholder and takes the Door's task name; no existing Workstream is renamed, and a task names a Workstream as U6380b says.

Observer: `u6545b_workstream_default_name_is_numbered` in `apps/desktop/src/rail/` (an empty Rail, then `Workstream` taken, then `Workstream` and `Workstream 2` taken, give the next name) and `u6380b_a_door_names_its_workstream` in `crates/agents/tests/scenarios/naming.rs`, extended so a Workstream named `New Workstream` still takes the Door's task name. Update the `u167_` tests in `apps/desktop/src/rail/u167_default_name.test.tsx` and `WORKSTREAM_STEM` in `crates/agents/src/name.rs`, and cut any test these make redundant (rule 10).

Regression checks on main: `scenarios/ui-form-controls.md`, heading U4382a, and `apps/desktop/src/ui/Field.css` hold the frame; `docs/design-system.md`, heading “The checks”, and `apps/desktop/src/testing/checks.ts`, functions `d2`, `d5` and `d6`, hold the Checks U6545a moves. Scope (policy): `apps/desktop/src/`, `packages/lint/`.

## Menu rows match the Select list

Acceptance for #6870. Specification only; the implementation is built from the Issue once this scenario is on `main`. Progress and engineering questions belong on the Issue. Extends U4382a: its Select list row holds for every menu built on `ui/Menu`.

**U6870a A menu draws the Select list's surface, rows and highlight.** Given the App at 1512×950, when the user opens the Rail's + menu (Agent, Workstream, Mode, each with a key chip) and a Rail row's context menu, and highlights a row by pointer and then by arrow key, then in dark and light:

1. The surface and rows of every menu built on `ui/Menu` take the Select list's metrics: surface padding `--space-1`; rows `--space-1` block by `--space-2` inline, min-height `--space-5`, `--radius-control`.
2. A highlighted row, by pointer or by arrow key, draws the Select list's `--selected` wash and `--text` ink, and its key chip brightens with it. A disabled row draws no wash.
3. The highlight changes with no transition. The menu's open and close motion, items, order and keys are as before.
4. In a menu with key chips, the chips form one right-aligned column, at least `--space-5` after the widest label.
5. `ui/Menu.css` holds these rules once; no menu keeps a copy of them, `.rail-create-menu`'s grid gap included. No Token is added.

Observer: the design critic judges `just capture U6870a` against D2, D5 and D6 (policy): dark and light, 1512×950, the + menu and the Rail row context menu, each at rest, with a pointer-highlighted row and with a key-highlighted row, beside main's. No test checks padding, gap or colour (rule 10); the existing menu behaviour tests stay unchanged and pass (policy).

**U4382b a focused shared field draws one ring.** Work order: [#10490](https://github.com/saadshahd/roundup/issues/10490). Source: the owner, 2026-12-17, on the open Pad "CI Rules & Zero-Cost Stack" in the Walk view: "see that bottom of the screen - that's a bug"; "alignment style text size all is broken". Amends U4382a's focus row. Given any shared field (`ui/Field.css`), such as the Pad search, when it takes keyboard focus, then its ring lies on the field's border and reads as one ring, not a border inside a ring. Policy: the `roundup/no-focus-ring` rule in `stylelint.config.mjs` stays on and pins the new offset for `ui/Field.css` in the same PR; no skip or exempt entry for the file; Tokens only. Observer: the critic (D5, D6); no test checks looks (rule 10).
