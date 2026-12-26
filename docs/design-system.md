# Design system: quiet native

Motion target: U3010a–d (`scenarios/ui-motion.md`) supersede only this document's CSS-only easing, old Drawer/Todo timings, ink-only press and reduced-motion-zero clauses. Pointer press adds scale without a background; key actions stay instant; non-key reduced motion uses a 150 ms opacity fade. `docs/motion.md` carries the complete target. The implementation must update D9's observer and Token values together; this specification changes neither production Check code nor Tokens.


How the App looks. `docs/wireframes.md` says what each screen holds and where; this file says how it is drawn. Where the two disagree on look, this file wins: it replaces the wireframes' "ink is the only colour" and "no borders" rules (the Glyph set, the visibility rule and the layout stay).

The direction: a Mac app that stays out of the way. System sans for the chrome; mono for code, button action captions and key chips. Soft surfaces, small coloured Glyphs, nothing moves unless the user acted or an Agent finished a Todo the user can see (U3010c, U3770), or the Workstream timeline's window slides with time while an Agent it shows runs (U3768e, U3768f); no shimmer or pulse. Light and dark.

Every rule below is a check with an id. A check passes or fails; it has no score. The same checks run twice: as `vitest` tests in `just check` (the gate), and by the Design critic on the real rendering (advisory). One module measures them for both (U137). D18 is the critic-only visual exception: its contact sheet and approval are required for U401’s Blocked-mark implementation, with no automated visual assertion or owner Mac observation.

## Six rules

| # | Rule | Checks |
|---|---|---|
| 1 | Every look value is a Token; no other value is drawn. | D1, D2 |
| 2 | Hue is rare and means one thing: a Kind, or the one accent. | D3, D4 |
| 3 | Anything clickable looks clickable and answers at once. | D6, D7 |
| 4 | A check passes or fails on measured values, on screens the Builder did not tune for. | D1 to D16, the held-out list |
| 5 | A visual change is judged against the build before it, not against taste. | the baseline protocol |
| 6 | A word shown on every row appears only when it differs from what the reader expects. | U189 |
| 7 | Every word the App writes is in sentence case. | D15 |

## Tokens

Pad Blue and Purple use `--pad-blue` and `--pad-purple` (Radix scale 11). Pad Green and Amber use `--pad-green` and `--pad-amber` (scale 12), retaining text contrast on callout and code grounds. Red uses the existing role. Highlight uses `--pad-highlight` (amber 4) and `--pad-highlight-ink` (amber 12). Overlapping text colour and highlight use that colour’s Radix scale 12 to retain D5 contrast in either nesting order. Radix light/dark scales supply both schemes.

Pad fenced code maps keyword, string, number and comment classifications to `--red`, `--accent`, `--pad-amber` and `--grey`, respectively. These existing Tokens adapt to light, dark and increased contrast; no editor theme supplies colour literals.

`--text-selection` uses `--button-accent-fill` and `--text-selection-ink` uses `--button-accent-ink` in both schemes and increased contrast. Row/tab selection uses the green `--selected` wash; existing shared-form focus rings use `--accent`. A Terminal cell's selection swaps its scheme's `--terminal-foreground` and `--terminal-background` (U3517c), so selected text reads at the contrast of unselected text.

All Tokens live in one file, `apps/desktop/src/tokens.css`. No other stylesheet, and no inline style, holds a colour, font size, radius, shadow, duration or easing literal; it reads `var(--…)`. Spacing uses the space Tokens, and `0`.

Starting values. The thresholds in the checks are fixed; a value that fails a threshold is changed, never the threshold.

| Token | Light | Dark | Use |
|---|---|---|---|
| `--ground` | `var(--gray-1)` | `var(--terminal-background)` | the pane and the Drawer |
| `--sunken` | `var(--gray-2)` | `var(--terminal-background)` | the Rail and the Shelf |
| `--hover` | `rgba(0,0,0,.04)` | `rgba(255,255,255,.06)` | a row or button under the pointer |
| `--row-walk-wash` | `color-mix(in srgb, var(--text) 10%, transparent)` | same | a Pad or Todo row walked to by keys, renamed or pressed (PA34) |
| `--selected` | `rgba(178,51,0,.07)` | `rgba(252,106,62,.08)` | the selected row |
| `--selected-hover` | `rgba(178,51,0,.10)` | `rgba(252,106,62,.10)` | the selected row under the pointer |
| `--scrim` | `rgba(0,0,0,.40)` | same | darkens the centre beneath an overlay Shelf |
| `--text` | `var(--gray-12)` | `var(--gray-12)` | body text |
| `--grey` | `var(--gray-11)` | `var(--gray-11)` | secondary text, Glyph tone of `blocked`, `idle`, `done` |
| `--disabled` | `#707070` | `#999999` | the label of a button that cannot act (4.5:1 on `--ground` and `--sunken`) |
| `--press-opacity` | `0.9` | same | immediate button feedback, including filled buttons and independently coloured Glyphs |
| `--accent` | `#b23300` | `#fc6a3e` | Glyph tone of `working`, the primary action, the native Terminal's cursor (GT35) |
| `--fork-red` | `#cb0011` | `#fe6a74` | the red swatch of the Fork sheet (FS5979c); the `--accent` of the red Fork colour |
| `--fork-orange` | `#b23300` | `#fc6a3e` | the orange swatch of the Fork sheet (FS5979c); the `--accent` of the orange Fork colour |
| `--fork-amber` | `#905b00` | `#fcbd4f` | the amber swatch of the Fork sheet (FS5979c); the `--accent` of the amber Fork colour |
| `--fork-green` | `#007531` | `#4ffc97` | the green swatch of the Fork sheet (FS5979c); the `--accent` of the green Fork colour |
| `--fork-teal` | `#007168` | `#4ffcee` | the teal swatch of the Fork sheet (FS5979c); the `--accent` of the teal Fork colour |
| `--fork-blue` | `#0057d1` | `#4f97fc` | the blue swatch of the Fork sheet (FS5979c); the `--accent` of the blue Fork colour |
| `--fork-violet` | `#6200d1` | `#bd85fd` | the violet swatch of the Fork sheet (FS5979c); the `--accent` of the violet Fork colour |
| `--fork-pink` | `#c40069` | `#fc4fac` | the pink swatch of the Fork sheet (FS5979c); the `--accent` of the pink Fork colour |
| `--amber` | `var(--amber-11)` | `var(--amber-11)` | `needs-you`; the overloaded-Mac mark (OVL2) |
| `--red` | `var(--red-11)` | `var(--red-11)` | `error` |
| `--green` | `var(--green-11)` | `var(--green-11)` | an Extension panel's pass glyphs and `+` lines (U8070) and a machine health dot that is reachable; nothing else |
| `--meta` | `#747474` | `#999999` | the third ink: time, model and notes in an Extension panel (U8070); Light is the lightest grey holding 4.5:1 on `--ground`, Dark holds 6:1 |
| `--hairline` | `rgba(0,0,0,.10)` | `rgba(255,255,255,.12)` | the one permitted border |
| `--scrollbar-thumb` | `rgba(0,0,0,.30)` | `rgba(255,255,255,.30)` | the thumb of every scrollbar, shown only while the pointer is over its scrolling element (U3747) |
| `--elevation-contact` | `0 2px 4px 0 rgba(0,0,0,.12)` | `0 2px 4px 0 rgba(0,0,0,.28)` | tight contact shadow on floating surfaces and the Shelf |
| `--elevation-ambient` | `0 12px 24px 0 rgba(0,0,0,.12)` | `0 12px 24px 0 rgba(0,0,0,.40)` | softer ambient shadow; blur exceeds the contact layer |
| `--elevation-ring` | `0 0 0 .5px rgba(0,0,0,.16)` | `0 0 0 .5px rgba(255,255,255,.20)` | the floating surface edge; never a focus or control ring |
| `--elevation` | `var(--elevation-ring), var(--elevation-contact), var(--elevation-ambient)` | same | one shared recipe for the Drawer, Shelf, floating surfaces and Terminal Bubble |
| `--shadow-scroll` | `inset 0 8px 8px -8px rgba(0,0,0,.18)` | `inset 0 8px 8px -8px rgba(0,0,0,.6)` | a Shelf list's clipped edge (U371) and the Rail tree's top edge beneath the pinned Overview band (U2716a) |
| `--row-text-inset` | `44px` | same | U131 title inset, including leading slots; the distance from the panel edge to first text, shared by Rail, Shelf rows and Terminal tabs (U5147d) |
| `--flat-tab-edge` | `1px` | same | the shared flat tab's border or inactive spacer; included in U131's Terminal title inset |
| `--length-zero` | `0px` | same | typed zero for length calculations, gradients and fallbacks |
| `--hairline-width` / `--stroke-width` / `--tick-border-width` | `1px` / `2px` / `1.5px` | same | hairlines, placement marks and the Ask tick |
| `--scrollbar-thumb-width` | `6px` | same | xterm scrollbar thumb width |
| `--window-header-height` / `--drawer-min-width` | `38px` / `560px` | same | existing header and Drawer geometry |
| `--rail-menu-min-width` | `132px` | same | Rail context menu limit |
| `--ask-width` / `--ask-menu-width` | `640px` / `320px` | same | Ask field and its picker |
| `--pad-editor-height` | `360px` | same | Pad editor preview height |
| `--pad-chart-height` | `240px` | same | Height of a Mermaid chart's plot (U7312c) |
| `--switcher-width` / `--capture-width` / `--dialog-min-width` | `480px` / `480px` / `360px` | same | existing switcher, Capture and dialog geometry |
| `--duration-instant` | `0s` | same | instant press feedback, keyboard paths and reduced motion |
| `--centre-min-width` | `388px` | same | the centre floor and Shelf reservation threshold (U371, U389) |
| `--shelf-width` | `320px` | same | the open Shelf's width (U371; #622 makes it resizable) |
| `--text-pad-subheading` / `--text-pad-heading` | `20px` / `24px` | same | legacy Todo headings and Pad document title |
| `--radius-row` / `--radius-control` / `--radius-drawer` | `6px` / `6px` / `12px` | same | selection band, buttons, Drawer, Terminal bubble (U523) |
| `--easing-out` | `cubic-bezier(0.32, 0.72, 0, 1)` | same | every eased motion (`docs/motion.md`, U2579a) |
| `--duration-drawer` | `250ms` | same | the Drawer's slide in and out (`docs/motion.md`, M3 duration target; U3010b's 250 ms spring target) |
| `--duration-toast` | `150ms` | same | a Toast's enter and exit (`docs/motion.md`, ~150 ms, U414) |
| `--duration-todo` | `150ms` | same | the Todo fold and row slide (`docs/motion.md`, ~150 ms, U3010c) |
| `--duration-copy` | `1500ms` | same | local clipboard acknowledgement lifetime (U3010c M8); renews only after success |
| `--ease-todo` / `--ease-pop` | `cubic-bezier(0.22, 1, 0.36, 1)` / `cubic-bezier(0.34, 1.56, 0.64, 1)` | same | a finishing Todo's tick, strike, bar and count / the ring's overshoot (`docs/motion.md`, U3771) |
| `--duration-tick` / `--delay-tick` | `420ms` / `160ms` | same | the tick draw (U3771) |
| `--duration-ring` | `560ms` | same | the ring pop (U3771) |
| `--highlight-peak` | `0.12` | same | the opening opacity of a rename's highlight (U8132b) |
| `--duration-strike` / `--delay-strike` | `620ms` / `220ms` | same | the label strike (U3771) |
| `--strike-thickness` / `--strike-offset` / `--stroke-tick` | `1px` / `55%` / `1.5` | same | the label strike line's thickness and height in the label, and the tick mark's stroke width (U3769) |
| `--duration-bar` / `--duration-count` | `1100ms` / `560ms` | same | the progress bar fill / the count roll (U3771) |
| `--duration-crossfade` | `120ms` | same | a base interval (`docs/motion.md`, 120 ms); the working arc uses `--duration-working` (U446). U105 periphery dimming is retired |
| `--duration-working` | `960ms` | same | Motion working arc; cancelled on Kind change, disposal or live reduced motion |
| `--easing-working` | `cubic-bezier(0, 0, 1, 1)` | same | constant working turn |
| `--easing-glyph-in`, `--easing-glyph-out` | `cubic-bezier(0, 0, 0.58, 1)`, `cubic-bezier(0.42, 0, 1, 1)` | same | overlapping glyph fades, including the static reduced-motion quarter |


Type: `--font-ui` is `-apple-system, BlinkMacSystemFont, "SF Pro Text", system-ui, sans-serif`; `--font-mono` is `ui-monospace, "SF Mono", Menlo, monospace`. The steps are `--text-caption` 11, `--text-small` 12, `--text-body` 13, `--text-row` 14 (every Rail row's name), `--text-title` 15, `--text-lead` 20 (an Extension panel's first line), `--text-pad-subheading` 20 and `--text-pad-heading` 24 px. Weight is 400, 500 or 600. Tracking is `0` at body and below, `-0.01em` at title (apple-design: tracking follows size).

The App inherits `--font-ui`; code, paths, diffs, ids, button action captions and key chips select `--font-mono`; Terminal output selects `--font-terminal`. `--mono` aliases `--font-mono` in the Token file. Static interface typography uses the listed type steps. U102’s user-adjustable Terminal font starts at `--text-terminal` and changes in 1 px increments within `--text-terminal-min` and `--text-terminal-max`; this scale applies only to the Terminal, not the Rail or other interface text.

U5574 Pad documents use `--pad-text-body` B = 15 px × interface scale and `--pad-type-ratio` r = 1.125. `--pad-text-small` is B/r; h4, h3, h2 and h1 are B×r through B×r⁴ (16.875, 18.984375, 21.357421875 and 24.027099609375 px at default scale). h5/h6 keep the h4 role. Code uses the small step and the existing monospace font; cells use body. These roles apply to the Pad drawer's editor and its read-only binding. Todo, metadata, toolbar, document title and Terminal retain their previous roles.

`--pad-rhythm` is 4 px × interface scale. Named integer steps: item gap 1, heading-after/cell-block 2, cell-inline/code inset 3, block gap 4, section-before 8. Body and h4/h3 line boxes are 6 units; h2 is 7 and h1 is 8, giving tighter heading leading than body. Empty paragraphs, headings and code blocks retain their source node and native caret with zero height and inter-block margin; empty code also has zero block padding. Placeholder text does not paint over the following block; source is never removed. First blocks have no preceding section gap. D2 admits only these modular sizes and rhythm steps within Pad document descendants, alongside existing interface steps.

`--pad-reading-width` includes a 54ch prose column plus existing gutters. The rendered observer records actual full-line strings/counts; the critic judges 60–75 characters at reading width. Narrow drawers use available room. Paragraphs use pretty wrapping and headings balance wrapping, with native fallback. U5560a Wide/Full remain measure exceptions when implemented.

The reserved message line (`--line`) is 24 px in both schemes, including its actions. It stays mounted when empty; compact surfaces reserve an overlaid edge instead.

Space: `--space-1` to `--space-6` are 4, 8, 12, 16, 24, 32 px. A Rail row is 28 px high. U2716a specifies a future pinned 40 px Overview band above the scrolling Rail tree, with `--space-3` inline inset, a 24 px icon tile and `--text-row` at weight 400; its count rides beside the name. `--measure` is `56rem`, the Thread's column width (D11).

Mono is for the Terminal, paths, ids, code, button action captions and key chips (#5557 implementation acceptance). Every other word is `--font-ui`. Content names, including Workstream, Todo, Pad and Project names, stay `--font-ui` even when their container is a button; the shared mono rule selects the `data-button` action kinds.

## Colour

Kind has two carriers, a Glyph shape and a tone. The shape is enough on its own: colour never carries a Kind alone. Ink (hue only, never a weight change) stays what `GLOSSARY.md` says: only `needs-you` and `error`.

| Kind | Glyph | Tone | Ink |
|---|---|---|---|
| `error` | `⊗` (cross in a disc; U401) | `--red` | yes |
| `needs-you` | `◉` (disc in a ring; U401) | `--amber` | yes |
| `working` | `◔` (turning quarter; U401, U446) | `--accent` | no |
| `blocked` | `⊖` (ring with horizontal centre bar; U401) | `--grey` | no |
| `idle` | `○` (empty ring; U401) | `--grey` | no |
| `done` | `✓` (check in a disc; U401) | `--grey` | no |

Outside U4464’s fixed primary-fill/key exceptions, three hues exist in the App: `--red`, `--amber`, `--accent`; `--green` joins them only for an Extension panel's pass glyphs and `+` lines (U8070) and a reachable machine's health dot; `--amber` also draws an unreachable machine's health dot, and the overloaded-Mac mark at the foot of the Rail (OVL2), with no `error` or `needs-you` row on screen. Surfaces are neutral. A screen with no `error` and no `needs-you` shows no red and no amber.

## Click targets

**Ghost, icon and disclosure buttons (U510)**: quiet, add, row-action and icon buttons draw no fill, border, radius or inline padding on hover or press. Hover moves the ink from `--grey` to `--text`; press dims it to `--ink-pressed`; a label and its chevron sit `--space-1` apart. Focus never draws a ring (U3528). A toggled icon keeps its persistent selected surface with no hover or press fill. A control resting on a selected wash (the Rail's selected-row Add Agent, a selected tab's ×) rests at `--ink-rest-selected`, a step below hover's `--text`. U2716a specifies the Project root as a future pinned Overview band: its hover wash, selected ground and icon tile follow that scenario, with U362's Todo drop highlight preserved. Tabs and a row's pads count (`display: none` while the pointer is near its row) keep their existing behaviour; `apps/desktop/src/app/u510_ink_feedback.test.ts` inventories every other caller on `tree-40`, `thread-report`, `tabs-8` and `door-stopped`.

A click target is any element with a click, press or key handler, a `button`, `a` or `[role=button|row|tab]`, or `cursor: pointer`. Each has these states. Focus adds no paint and pressing adds no background (U3528):

| State | Looks like | When |
|---|---|---|
| rest | its resting surface; a button also has a label in `--text` or `--grey` and a hit height of at least 24 px | always |
| hover | `--hover` surface, cursor `pointer` | pointer over it |
| pressed | unchanged background; existing ink feedback only | from `pointerdown`, before `pointerup` |
| focus | controls keep no outline or focus shadow except shared forms (U4382a); Terminal, Rail, Shelf and Drawer mark actual region focus with an inset accent outline (U4685a/b) | pointer and keyboard |
| disabled | `--disabled` text, cursor `default`, `aria-disabled`, no hover or pressed change | when it cannot act |

A `textarea` is a text field, not a pressed surface: D6 and D7 skip it, because it answers with a text cursor while focused (U3528) instead of a hover surface, a pointer and a pressed style.

A disabled button stays focusable and keeps `aria-disabled="true"`, never the `disabled` attribute, so its reason can be read as its `title`; its handler does nothing while it is set.

A word such as `stop`, `close` or `promote` is a button, not text: it has ink feedback and a 24 px hit height even though it rests as plain `--grey`.

### Todo plans and dependency groups (U3808–U3811)

An Agent's latest eligible recorded Hand-off reads `now` beside its title and marks its treeitem as the current step. Unknown Hand-offs show no marker; no Kind or list position guesses it. Done remains the native tick's accepted value.

The first blocker in an owner group defines nesting even when done. A parent keeps its descendants, their own progress bar and a separate disclosure; its title strikes only when every descendant is done. Locked rows name all open blockers. Neither disclosure nor progress changes Todo facts. A visible final-child completion finishes its tick/strike and bar before folding; only the first newly unblocked successor per owner unfolds. Mount, scope changes and hidden completions settle without replay; reduced motion settles immediately.

### Button kinds

Every button of the Rail, Shelf, Drawer, Thread and centre is one of five kinds and carries `data-button` naming it. `apps/desktop/src/buttons.css` is the one stylesheet that draws a button: one rule per kind, from Tokens, and no other stylesheet sets a `background`, `color`, `border-radius` or `padding` on a `button` (a component sets layout, and the hooks `--button-surface`, `--button-inline`, `--button-lead` and `--button-radius`). `data-feedback="ink"` swaps hover and press surfaces for ink only (U523). A button inside a row keeps its kind. A row is not a button: a `treeitem` row of the Rail, a Shelf row and a Todo's title take no `data-button` and are drawn by U172.

| Kind | Rest | Use |
|---|---|---|
| primary | `--accent` label | the one action of a state |
| quiet | `--grey` label (`--text` on hover), no surface | a word that acts; a link in a caption line stays in the text flow |
| add | a `+` mark and a label, quiet | trails a list or group, or, as the Rail's `+ Workstream` (U391), fills the Rail's bottom edge |
| row action | a word or mark in `--grey`, shown on a row's hover, focus or selection, always reachable by keyboard | `Move`, `Complete`, `Start supervisor` |
| icon button | a 16 px mark in a 24 px square, with an `aria-label` | Close, Remove, Collapse |

An icon toggle with `aria-pressed="true"` uses `--text` on `--selected`, `--selected-hover` on hover, and keeps that background from `pointerdown` (U3528). Every kind has the five states above. Pressed adds no background; the label tone of disabled is `--disabled`.

## Surfaces and depth

The Rail and the Shelf sit on `--rail-ground`: in Light it is `--sunken`, shaded below the pane; in both System-dark and explicit Dark it is Radix gray 1 (`#111111`), one neutral step darker than the pane and the Terminal (`#1a1b1d`, U4456c, U6230), and inside either region `--sunken` resolves to it; floating surfaces retain a distinct opaque neutral `--surface`. Row washes are translucent so each retains the region beneath it. The disabled neutral tones lie between Radix gray 10 and 11, distinct from enabled grey labels while retaining D5. The pane and the Drawer sit on `--ground`. Regions are told apart by space, by the change of ground in Light, and by one hairline on the Rail's trailing edge and one on the Shelf's leading edge, each a Resize edge the user drags or keys to change the width (U389, U390). The only borders allowed are `1px solid var(--hairline)`, on the Rail's trailing edge and the Shelf's leading edge, and the Drawer's leading edge (U134), plus the 1 px `--hairline` U172 draws between the Rail's blocks (a line above each Workstream row but the first) and as the rule of a group head. Only the Drawer, a Terminal bubble, floating menus and the open Shelf cast a shadow (`--elevation`), and clipped Shelf lists (U371) and the Rail tree beneath its pinned Overview band (U2716a) show `--shadow-scroll`. The Shelf spans the window's trailing edge from top to bottom, below the Drawer (U369 to U371). It reserves its width when the window less the Rail and Shelf leaves at least `--centre-min-width` (388 CSS px); below that floor it overlays the unchanged centre with a `--scrim` scrim. The Drawer owns the centre reservation while open. The Shelf has one `--hairline` on its leading edge instead of a top edge; its two tabs are quiet buttons (U373), and its shared scope toggle is an icon button beside the hide arrow (U470). The open and close slide and overlay scrim opacity use the Drawer's duration and ease-out curve (`docs/motion.md`); the scrim stays mounted through closing and reverses from its current opacity. A translucent surface (`backdrop-filter`) is never placed over another (apple-design: never stack light materials), and the terminal never sits under one (U5), except the background Agent pane beneath an activated, focused Terminal Bubble (U2742a); a bubble has `--radius-drawer`, `--elevation`, zero outer padding, an opaque `--surface` 32 px bar separated by a 1 px `--hairline` from the `--terminal-background` canvas, a 12 px opaque `--terminal-background` bottom cap, left-aligned 13 px name with no status, and trailing ink-only `Minimise`, `Maximise`/`Restore` and `Close` icon buttons (U2307c, U3704); the open bubble sits in the browser top layer, above every `z-index` (U2307b).

Floating layers (U3295a): one order in `tokens.css`, with the stacked surfaces of U9870 ranked between `--layer-popover` and `--layer-dialog`, lowest first: `--layer-drawer`, `--layer-popover` (Popover, the ask surface; above the Drawer it opens from), `--layer-dialog` (Dialog, the switcher), `--layer-menu` (a Menu or Select, also when opened from inside a Dialog), `--layer-tooltip` (a label on any control, Drawer and Dialog ones included), `--layer-toast`. A floating surface takes its `z-index` from one of them and sets no number.

Three user settings change the look. Each has a rule in `tokens.css`:

- `prefers-color-scheme: dark` uses the dark column.
- `prefers-contrast: more` makes every `--hairline` 40% opaque and every `--grey` text `--text`.
- `prefers-reduced-transparency: reduce` removes every `backdrop-filter`, on elements and `::backdrop`, retaining Bubble dimming (U2742a).

## The checks

Except D18 and D19, each check is measured from computed style and the DOM of the running App, never from pixels, on every visible element of the screen, in light and in dark. A check that cannot measure fails; it never passes by default.

| Id | Passes when | Scenario |
|---|---|---|
| D1 | every computed colour, background, border-color, shadow, radius and duration is the value of a Token | U130 |
| D2 | every static interface font size is a type step; U102 Terminal sizing uses its bounded Token-defined scale; every margin, padding and gap is `0` or a space step, except U2541 `kbd.key-chip`: zero vertical padding and 5 px on each side matching `--key-chip-padding` (D1 still requires Token-only declarations). #5557 adds only an intra-chip gap of `calc(var(--space-1) / 4)` between keys, not letters within key names. This adds no general space step. The change map (`.change-map`, U8012c) takes a gap of `calc(var(--space-1) / 2)` between blocks, and no other element. The Window bar's Project tabs and queue (WB1, WB2, the owner's approved look of 2026-12-24) also take `calc(var(--space-1) / 2)` and `calc(var(--space-3) / 2)` as margin, padding and gap. A call row of a flow's call tree (`.flow-tree-rows .changes-row`, U7683e) carries its depth in `--flow-depth` and takes `calc(var(--space-2) + var(--flow-depth) * var(--space-2))` of leading padding, so each level steps in by one space step. Rail section alignment and grouping also satisfy the U4896 policy below. | U131, U4896 |
| D3 | every colour whose saturation exceeds 15% is `--red`, `--amber`, `--accent` or `--green` (pass glyphs and `+` lines of an Extension panel, and machine health dots, only); with no `error` or `needs-you` row on screen, no red or amber is drawn, except an unreachable machine's health dot and the overloaded-Mac mark (OVL2), both in `--amber` | U132 |
| D4 | every Rail, Shelf and Drawer item row (not editor menu categories or commands) shows one of the six Glyphs for its Kind; no Kind is drawn by colour only | U132 |
| D5 | text has at least 4.5:1 against its own ground, and a Glyph tone 3:1 (`done` is exempt as U4 says), in light and in dark | U4, U135 |
| D6 | every click target except a `textarea` retains hover feedback, keyboard reachability and a hit area at least 24 px high; control rings only on shared forms (U4382a); Terminal, Rail, Shelf and Drawer show actual region focus without moving content (U4685a/b) | U133, U3528, U4685a, U4685b |
| D7 | every click target adds no pressed background at `pointerdown`; ink feedback may remain (U3528) | U133 |
| D8 | no border is wider than 1 px or any colour but `--hairline` (the Rail handle's half-disc border turns `--accent` on keyboard focus, U6228h; a focused visual block's frame, `.visual-drawing-frame` or `.statechart-chart`, turns `--accent`, VF3); only the Drawer, the Terminal bubble, the Shelf, the peeked Rail (U6228), the Terminal's control overlay (U375) and floating menus have a shadow (menus use `--elevation` on their surface only), and a list's scroll shadow is `--shadow-scroll`; no `backdrop-filter` element contains another | U134, U371 |
| D9 | each duration is within 25% of `docs/motion.md`, and under `prefers-reduced-motion` all but the instant changes are 0; duration membership alone proves neither movement nor smoothness (U3010a, `scenarios/ui-motion.md`) | U5, U135 |
| D10 | D1 to D9 hold in both colour schemes, in `prefers-contrast: more`, and at 1280 by 800 | U135 |
| D11 | in the Thread, the column is at most `--measure` (`56rem`) wide, no rendered line holds more than 120 characters, and every row's text starts at one x within 1 px, at 1280 by 800 | U197 |
| D12 | in each of the Shelf's `todos` and `pads` lists, after U3708's tree indent, the Glyphs' left x are within 1 px of one another; first words align within 1 px among tick-only rows and among rows with a Glyph column (U3726); every later line starts at its own title's left x within 1 px; across the App, every icon beside text meets U86's x-height centring policy below | U360, U3726, U86 |
| D13 | in the Shelf, every text node is `--font-ui` unless it is an id, a path, code, a button action caption or a key chip (#5557 acceptance) | U360 |
| D14 | in the Shelf, no row has a fill, border or shadow at rest; the gaps between rows, from a head to its first row and between the two lists are space steps, equal across the lists; no title or name shows more than two lines or overflows its row | U360 |
| D15 | all App-authored text and accessible names come from their surface’s copy module (root composition uses `app`), with multiply consumed values in dependency-free `src/sharedCopy.ts`; its entries and formatter branches use sentence case and `GLOSSARY.md` user labels, with explicit section-head, acronym and authored-value exemptions | U471, U472 |
| D16 | in the Thread, every text node is `--font-ui` unless it is an id, a path, code, a button action caption or a key chip (#5557 acceptance), and no Agent name wraps | U425 |
| D17 | A tooltip sits against the element under the pointer that owns it. | U2749 |
| D18 | The design critic approves a greyscale contact sheet of all six production Kind Glyphs side by side at 16 px in both light and dark: idle/open ring, Blocked ring with a horizontal centre bar (⊖) in the same stroke and colour as the ring, working quarter, needs-you disc in a ring, error cross in a disc, done check in a disc. Every pair is distinguishable by shape without labels or colour; include three working-arc angles (U446). This is a critic-only visual Check, not a DOM or pixel-difference test. | U401 |
| D19 | For every added or changed icon, the design critic approves its meaning against the complete icon/status inventory below: one glyph identifies one concept, and section-head icons share no bare circle/dot/square family with their rows' status marks. Inspect changed production icons at their rendered size beside neighbours in light and dark; labels and colour cannot rescue a shape collision. | U4898 |

### Vendor sheet and the checks (U7283)

The U26 harness and `main.tsx` load one list of sheets, `apps/desktop/src/sheets.ts`, with ui-sdk's `@ui-sdk/core/web.css` first. D1 and D2 judge the App's own styles and tell the vendor sheet from the App's by the sheet that owns the rule, never by a value, selector or colour: D1 skips the rules of the `style` element whose `data-vite-dev-id` names `@ui-sdk/core/…/web.css`, as it skips `tokens.css`'s Token definitions; D2 skips a margin, padding or font size only when every rule matching the element that declares it sits in that sheet. A rule of the App that declares it, a Token override of a vendor rule included, makes the value the App's, and D1 and D2 judge it. The sheet sits in `@layer ui-sdk`, so every App rule wins over it whatever its specificity.

#### Vendor defaults kept

Each rule of `web.css` that moves a computed style of an element the App renders is overridden with Tokens (`ui/Tabs.css`, `ui/Tree.css`, `ui/Toast.css`) or listed here by its selector with its reason. `u7283c_every_kept_vendor_rule_is_named` fails on an entry that matches no rule of the sheet.

- `:where(:root, :host)`: defines the `--ui-*` custom properties and `color-scheme` that the vendor's own rules read; the App draws with its Tokens and reads none of them.
- `[data-slot]`: `box-sizing: border-box`, the box model every App rule is written for.
- `:where(a, button, input, select, textarea, label, summary, [data-slot])`: `touch-action: manipulation` and a transparent tap highlight, behaviour with no colour or space of its own.
- `[data-slot="tree"]`: `display: flex` in a column, the layout the Rail and Shelf trees build on; its gap, width, padding, font size and colour are overridden in `ui/Tree.css`.
- `[data-slot="tree-indicator"]`: `display: inline-flex` and `flex-shrink: 0`, the chevron's box; its colour and rotation are overridden in `ui/Tree.css`.
- `[data-slot="toast-list"]`: the stack's flex column, zero margin and padding and no list marker; its gap is overridden in `ui/Toast.css`.

### Library overrides in Pad and Todo sheets

- Crepe and ProseMirror themes are not imported: their literal declarations enter D1 even when a later rule overrides them.
- Some rules stay unlayered or carry extra specificity, to win over library and reading sheets whatever the chunk load order.
- Crepe's inline heading menu is clipped by a scroll container, so opening it releases the overflow.
- Excalidraw's z-indexed layers are stacked inside the surface, so Edit and the box buttons still take clicks.
- Excalidraw 0.18.1 draws its compact bottom bar on short canvases with no prop to drop it, and its button colour rule outranks the quiet ink.
- Crepe shows the block menu before floating-ui places it, so it stays hidden until placed, or a resting pointer picks an item.
- Crepe's reset replaces native text selection with its object-selection wash.
- The active-row slot has a fixed width, because a `ch` width grows with the row's bold face.
- ui-sdk gives every radio slot a fixed control height with no wrapping, which clips a pick cell to one letter.
- Todo drawer rows inherit one font size, so the `ch`-based reading width resolves to the same edge.

### Icon meaning and inventory (U4898)

D19 is critic-only specification policy; it adds no DOM, SVG-path or pixel assertion. Apply it to every PR adding or changing an icon, including a direct library import, status mark, dynamic name or wrapper caller. Resolve every alternative, assign its existing glossary term and role (identity, state or action), then compare the changed glyph with all inventory rows. The same action across objects is one concept; two object terms are not. Bare circles, dots, squares and rotated squares form the status families; compound drawings such as `bot` and `workflow` do not become bare squares because they contain square nodes. Render each changed icon beside its actual neighbours at its production size in both themes. The critic's explicit D19 approval is the only outside visual acceptance; no user or Mac-only check is added. U4898 specifies the paired Rail captures and retains all other passing Checks.

This inventory records the U4898 implementation checkout, audited across all `Icon` callers, their dynamic providers, direct Lucide imports and non-Icon state marks. Paths are relative to `apps/desktop/src`. Multiple call sites with one glyph/role share a row; alternatives are listed explicitly. Existing cross-term uses are visible here, not evidence that D19 already passes; each changed glyph must be compared against the entire table.

| Glyph / alternatives | Glossary term and meaning | Call sites / resolved providers |
|---|---|---|
| `bot` | Agent — section identity | `rail/Rail.tsx`, `sections` AGENTS |
| `workflow` | Mode — section/create identity | `rail/Rail.tsx`, `sections` MODES and New Mode |
| `messages` | Workstream — section/create identity | `rail/Rail.tsx`, WORKSTREAMS and New Workstream |
| `circle` | Agent — create action identity | `rail/Rail.tsx`, New Agent |
| `layout-dashboard` | Project — overview navigation | `rail/Rail.tsx`, overview tile |
| `diamond` | Todo — open created content, not Mode | `rail/pads/AgentPads.tsx`, `PadsControl` |
| `check` / `order` (`file-text`) | Todo / Pad — Shelf identity; Pad row identity | `shelf/Shelf.tsx`, `ShelfTabs` through `ink/SectionHead.tsx`; `shelf/frame.ts`, `SHELF_TABS` / `PAD_ICON`; `pads/Pads.tsx` |
| `right` / `down` | Rail / Shelf / Todo / Draft — disclose content | `rail/RailRow.tsx`; `rail/Rail.tsx`, both recovery summaries; `ink/SectionHead.tsx`, branch indicator; `shelf/OwnerGroups.tsx`; `todos/Todos.tsx`, dependency trigger; `todos/TodoHistory.tsx`; `ui/Disclosure.tsx`; `ask/AskBar.tsx`, target summary; `todos/NewWorkstream.tsx`, picker trigger; `rail/RailHandle.tsx`, expand the Rail (`right`) and fold it (`left`) |
| `play` | Agent / Door / Terminal — start or resume | `rail/RowIcons.tsx`, resume; `rail/Rail.tsx`, Door action; `terminal/Pane.tsx`, preparation action |
| `rotate-cw`; `stop`; `more`; `folder`; `editor` | Agent / Mode / Worktree — restart; stop; actions; open folder; open editor | `rail/RowIcons.tsx`, `RowIcon` alternatives |
| `plus` | Agent / Todo / Pad / Terminal — add action | `rail/RowIcons.tsx`; `todos/Todos.tsx`; `todos/BlockerMenu.tsx`; `pads/Pads.tsx`; `bubbles/Bubbles.tsx` |
| `branch` | Worktree — changed-work navigation | `changes/WorktreeControl.tsx` |
| `memory` / `cpu` / `disk` | Resource use — resident memory / CPU / Worktree bytes | `resources/ResourceStrip.tsx`, `Value` through `Values` |
| `talk`; `export`; `trash` | Pad — send to Agent; export; delete | `pads/PadDrawer.tsx` |
| `trash` | Todo deletion — delete | `todos/TodoDrawer.tsx` |
| `edit` | Draft — recover | `header/ProjectTab.tsx`; `bubbles/Bubbles.tsx` |
| `x` | Project / Drawer / Draft / Terminal / Status — close or dismiss action | `header/ProjectTab.tsx`, close and copy failure; `drawer/DrawerHost.tsx`; `ink/ErrorLine.tsx`; `ui/IconButton.tsx`, `ExitButton`; `shelf/BulkDelete.tsx`, failure; `bubbles/Bubbles.tsx`; `bubbles/Bubble.tsx` |
| `minus` | Terminal — minimise action | `bubbles/Bubble.tsx` |
| `panel-left-close` / `panel-left-open` | Rail — fold / open the Rail (U7156b) | `rail/RailToggle.tsx`, through `ink/Icon.tsx` |
| `lock` | Agent — read-only state of a CI Agent's Terminal | `terminal/ReadOnlyMark.tsx` |
| `clock` | Later — footer-pinned Rail band identity | `rail/Rail.tsx`, `rail/railTree.ts` `laterBand` |
| `clock` | Snooze — put the shown ask in Later until a time (NQB1) | `header/NextSlot.tsx` |
| `check` | Settle — settle the shown ask (NQB1) | `header/NextSlot.tsx` |
| `arrow-left` / `arrow-right` | Next slot — previous / next ask (NQB2) | `header/NextSlot.tsx` |
| `pause` | Rail Agent row — stop action | `rail/RowIcons.tsx` |
| `left`, `dot`, `clear` | No active `Icon` caller | `ink/Icon.tsx`, mapped exports only |
| Kind Glyphs `○ ⊖ ◔ ◉ ⊗ ✓` | Kind / Glyph — idle, blocked, working, needs-you, error, done; D18 | `ink/KindGlyph.tsx`; consumers: `rail/Rail.tsx`, `rail/RailRow.tsx`, `ask/AskBar.tsx`, `ask/AskRows.tsx`, `todos/OpenRow.tsx`, `todos/Todos.tsx`, `todos/TodoDrawer.tsx`, `todos/TodoComments.tsx`, `drawer/DraftRecovery.tsx`, `importer/ImportPanel.tsx`, `switcher/Switcher.tsx`, `toasts/queue.tsx`, `inbox/Inbox.tsx`, `inbox/InboxRow.tsx` |
| `●` | Unseen — unread result / Terminal output | `header/ProjectTab.tsx`; `rail/RailRow.tsx`; `bubbles/Bubbles.tsx`, both tab presentations; `sharedCopy.ts`, `unseenMark` |
| `↑`, `✓ ✗ … — ! ⚠ ?`, PR number and stale text, `—` | Worktree state — ahead, CI, PR, stale or unavailable | `rail/RailRow.tsx`, worktree chips; `rail/copy.ts`, Worktree formatters |
| `maximize` / `minimize` / direct Lucide `maximize` / `minimize` / `x` | Bubble / Drawer / Shelf — resize / close actions | `bubbles/Bubble.tsx`; `drawer/DrawerHost.tsx`; `app/Layout.tsx` |
| Direct `arrow-up-right`; `list-checks`; `grip-vertical` | Todo — open; Todo — triage; Pad order / Rail / Todo — reorder | `todos/OpenRow.tsx`; `todos/Todos.tsx`; `ui/sortable.tsx` |
| Direct `hourglass`; `check` / `minus`; `chevron-down`; radio dot / switch thumb | App / Project — loading; Todo or form value — checked / mixed; form choice — disclosure; selected/on state | `App.tsx`, `ui/Deferred.tsx`; `ui/Checkbox.tsx`, `ui/Combobox.tsx`, `ui/Select.tsx`; `ui/RadioGroup.css`, `ui/Switch.css` |
| Fixture `○`, literal `+` / `×` | Glyph / Project — test-only row mark and controls | `ui/u483Fixture.tsx`; `ui/u474Fixture.tsx`, `ui/u491Fixture.tsx` (Kind Glyph and Toast); excluded from production meaning decisions |


## Icon and text centring (U86)

D12's vertical clause is specification policy until implemented. The design critic rejects any icon/text pair whose visible mark centre is more than 1 CSS px above or below the first line's x-height centre. Measure the mark between its topmost and bottommost painted strokes, excluding its hit area; measure the text between its baseline and the top of a lowercase `x` in the label's resolved font, size and weight, including for headings, digits and wrapped labels. In the Todo done summary, the check centres on the count/`done`; `Clear done` shares the text baseline within 1 CSS px.

One shared rule using Token-defined icon boxes and line heights covers status/name pairs, Rail rows and section heads, icon-labelled buttons, Todo and Ask rows, and menus throughout `apps/desktop/src`. No per-row, per-surface or per-icon vertical compensation is allowed. Row heights, horizontal columns, selection alignment, vector shapes, accessible names and D6 hit areas remain. This replaces only the optical-baseline clause of D8 under “Design-system pass requirements (U130–U137)” below; its inset requirement remains.

The critic uses U86's call-site inventory and paired main/head dark 1512×950 captures, including Todo done summary, Rail, Ask, every Kind, opened menus and visible failure feedback. Rest, hover, keyboard focus and selection all meet the same tolerance. This optical clause is judged on rendering, an exception to the computed-style-only measurement above; no unit or browser layout assertion is added. Existing automated Check readings supplement the capture comparison; no Check passing on main may regress, including D2, D5 and D6.

### Rail section edges and spacing (U4896)

D2 additionally requires one Token-based leading inset rule for Rail section heads and rows: each depth-zero leading mark aligns with its section-head icon within 1 CSS px; nested marks, tree connector paint and empty/placeholder text never start more than 1 CSS px before it. Section chevrons and row drag grips share one Token-based trailing column, their rendered marks centred within 1 CSS px across depths. The Token gap before the next visible section head exceeds every within-section adjacent-row gap; a collapsed section measures from its head, and an absent section leaves no gap. Preserve existing row heights. Under U4896, row actions show only on row hover or focus-within; selection alone leaves them hidden, with just the mark, name and handle at rest. Every action remains keyboard reachable; focus-within reveals it without moving the columns.

This is specification policy until U4896's implementation lands. The design critic judges all sections and row kinds in paired main/head dark/light captures at 1512×950 with 252 and 480 CSS px Rails, using the full fixture/audit in `scenarios/ui-rail.md`, U4896, including selected/unselected rows at rest, hover only, focus-within only and after both leave. Actions visible on selection alone fail U4896; actions unreachable by keyboard fail D6. A mark or connector before its head, a misaligned trailing centre, or a section gap no larger than its row gaps fails D2. Existing automated D2 readings alone do not prove this addition; no layout unit test is required or allowed. All other Checks passing on main must still pass.

## Text case

Sentence case: the first word capitalised, the rest as in prose (`Start supervisor`, `Send`, `No checkpoint yet`, `Clarifying: What is this Workstream for?`; a word after a colon is capitalised like a first word). A `GLOSSARY.md` term without an explicit user-label mapping keeps its capital inside a phrase (`Workstream`, `Agent`, `Pad`). Exempt: section heads, which stay in spaced capitals (#1097); names, ids, paths, code and text the user or an Agent wrote, as written (a Workstream named `workstream` stays lower case); Terminal text and Agents' output. An add button reads `+ ` then the term (`+ Workstream`), with no `new`. This replaces `docs/wireframes.md`'s lower-case click-target rule.

All App-authored text comes from `apps/desktop/src/<surface>/copy.ts`, where the surface is the caller’s first directory below `src` (nested callers share that owner, and root composition uses `app`). Values used by several surfaces live once in `apps/desktop/src/sharedCopy.ts`, which has no UI dependencies. Each surface references only the shared entries its callers need; there is no root catalogue, re-export shim or cross-surface catalogue import. Each copy module is at most 1000 physical lines. This includes accessible names, errors, statuses, hints, placeholders, tooltips, section heads and generated prose. Identifiers and RPC values keep code terms; App prose uses supervisor, work items and summary for Door, Shelf and Handoff. Other domain terms retain their user spelling. One catalogue-wide case observer replaces per-folder case checks while preserving their interaction and authored-text assertions.

## Held-out screens

A check is public; the screens it runs on are not all the Builder's. The critic also runs the held-out screens in `.agents/data/harness.md`, so a PR cannot tune one screen to pass.

## Ideas

The critic's report ends with an `ideas` list of at most three things that look wrong and no check covers. An idea is never a Todo and never a gate. The Builder run reads the ideas each batch. An idea that comes back three times becomes a check (`.agents/builder.md`).

## Baseline protocol

The critic captures `origin/main` and the PR head on the same seed, viewport, colour scheme and injected clock (`.agents/data/harness.md`, Captures); `loop/rules.sh delta` prints each check as `fixed`, `regressed`, `still-failing` or `still-passing`. A `regressed` check is a Todo of class `ux-checklist`, and a reject if it is in `just check`. A `still-failing` check is queued; it is a defect only once a scenario names it.


### U441 scoped header and tab Tokens

Root Tokens and painted surfaces outside the header stay unchanged. Backing values in `tokens.css` are assigned to the existing Token names at each surface; callers read only those names.

| Surface | Token | Light | Dark |
|---|---|---|---|
| header backdrop and bare header controls | `--ground` | root `--sunken` | root `--ground` |
| unselected tab base | `--sunken` | root `--sunken` | root `--sunken` |
| tab selected base | `--selected` | `rgba(178,51,0,.07)` | `rgba(252,106,62,.08)` |
| tab selected under pointer | `--selected-hover` | `rgba(178,51,0,.10)` | `rgba(252,106,62,.10)` |
| header rule and tab borders | `--hairline` | opaque `--gray-11` | opaque `--gray-10` |
| header and tabs | `--text` | root `--text` | root `--text` |
| bare header controls | `--grey` / `--disabled` | root `--grey` / `--disabled` | root `--grey` / `--disabled` |
| unselected tabs | `--grey` | root `--grey` | root `--grey` |
| tab controls | `--disabled` | `#707070` | `#999999` |
| header and tab focus | no paint (U3528) | none | none |
| header Ink and Tab marks, including overflow | `--red` / `--amber` | root `--red` / `--amber` | root `--red` / `--amber` |
| bare header controls | `--hover` | root values | root values |
| unselected tab and its × | `--hover` | root values | root values |
| × inside selected hovered box | `--hover` | root `rgba(0,0,0,.04)` | root `rgba(255,255,255,.06)` |
| selected tab controls | selected tab ground | unchanged | unchanged |

Paint order: opaque header, opaque tab base, one unselected hover wash (selected hover replaces its base), then the close control’s local wash and Ink. The name contributes no second wash. Press keeps the resting background; the selected name and × retain the Enter press through keyup or blur via the shared button pressed hook. Overflow uses unselected-tab values; the strip's edge caps keep their opaque rest surface and answer with ink only; rename uses its own tab ground and text. Tooltips, tab menus and close dialogs resolve the root Tokens. More contrast promotes each scoped grey to its local text and preserves the opaque hairline. D3 and D8 resolve their colour Tokens at the measured element; D1 accepts no caller colour literal.

The light header stays on root sunken. Borders carry ≥3:1 against the header and adjacent tab; selection uses a lighter ground and full ink, without a selected/header contrast threshold. Dark selected rest, hover and press stay no brighter than the corresponding selected Rail wash. Painted name buttons and rename fields carry exactly `--space-1` on both inline edges. The tab minimum includes those two insets outside U382’s eight-character text floor and the existing close target; the remaining box geometry belongs to U440.


### U2541 shortcut key chips

All App chips, including EmptyState, use the shared `KeyChip`, one plain `kbd` per press; a chord keeps its modifiers and final key together (U2541d, #5557 acceptance).
Labels remain `--grey`; chips use `--text`, `--font-mono`, `--text-small`, weight 500,
no border and a `--space-4` (16 px) height. Each modifier and the final key have `calc(var(--space-1) / 4)` between them inside the chip. Multi-letter key names stay whole. `KeyText` prevents copied chip strings; the desktop typecheck also checks shortcut attributes and renderer ownership.

| Token | Light | Dark |
| --- | --- | --- |
| `--key-chip-fill` | `var(--gray-3)` | `var(--gray-3)` |
| `--radius-chip` | `4px` | same |
| `--key-chip-padding` | `5px` | same |

Increased contrast retains the fill and promotes labels to text. Whole hints drop from
the end when space runs out (U2230b). Keys have no motion (D6).


## Terminal Bubble focus and return

Scoped to Terminal Bubbles (U2742a–d, `scenarios/ui-bubble-panel.md`); other App surfaces keep their rules.

| Belief | Rule and pass/fail observer |
| --- | --- |
| Focus on one matter | Only a user-activated Bubble with focus inside has one centre-pane backdrop: `--scrim` dimming and `--blur-bubble-backdrop` (12px in both schemes). Foreground text, header and controls stay opaque and unfiltered. Return removes the backdrop in the same render; no transition or delay. A new unfocused Run neither dims nor steals focus. U2742a App behavior and paired rendered captures decide. |
| Large enough to work; visibly temporary | Fresh unsaved rectangles use, on each axis, `size = min(paneExtent, max(existingMinimum, paneExtent - 192))`, `position = (paneExtent - size) / 2`. Nominal outer inset is 96 CSS px (three `--space-6` steps); retain the 24-column/6-row minimum and clamping. Preserve all saved rectangles and user-requested fill. U2742b rendered captures at 1512×950 and 1280×600 decide. |
| The Agent is the main thing | Return focuses the same selected Agent emulator through `Screens`, without Rail selection change or a tab/header focus stop. U2742c/d App typing proofs decide. |
| One shortcut both ways | One non-repeated ⌘B switches Agent → last-used eligible Terminal → Agent; a terminal tab restores its own Terminal. No second action or animation completion. U2742c/d App browser tests decide. |
| Temporary view, continuing work | Preserve Terminal identity, command, screen/scroll, draft input and saved rectangle; switching opens/closes nothing and writes no chord. Close stays destructive and separate. U2742c/d call and emulator assertions decide. |

Use the current Ark Panel and manual popover top layer. `.bubble-frame::backdrop` uses the existing pane origin and extent with `pointer-events: none`, so outside dismissal still reaches its target once (U2307a). Derive activation from shown/focus state; no persisted mode. Filters never nest. Reduced transparency clears filters on both elements and backdrops, retaining dimming. Only the background Agent terminal receives this blur exception; the Bubble keeps its opaque ground, radius, shadow, bar and internal inset (U523/U2307c). U2742's rendered observer checks layer bounds and foreground clarity; its recorded Mac observation checks actual chord delivery, direct focus return and WebKit rendering.

### U3512 shared floating surface

Native confirmations use the system's appearance. Every remaining web modal, anchored panel/menu and Terminal Bubble shares the recipe in `tokens.css`: opaque surface, 12 px radius and `--elevation`: a half-pixel edge ring, tight contact shadow and softer ambient shadow. Screen CSS owns content layout only. D8 allows this depth on `.app-dialog`, `.app-menu`, `.app-popover` and `.app-select-list` as well as its existing floating surfaces. Every `box-shadow` application, including scroll cues and resets, lives in `tokens.css`; Stylelint rejects the property elsewhere.

| Token | Light | Dark | Role |
| --- | --- | --- | --- |
| `--surface` | `#ffffff` | `var(--gray-3)` | Opaque floating surface |
| `--button-neutral` | `var(--gray-4)` | `var(--gray-4)` | Secondary/action button fill |
| `--button-accent-fill` | `#b23300` | same | Primary fill |
| `--button-key-ink` | `#fbe2da` | same | Dimmer readable key on primary fill |
| `--doodle-ground` | ground mixed with 5% black | ground mixed with 5% white | U5163 empty-view silhouette, below 1.2:1 contrast |
| `--button-accent-ink` | `#ffffff` | `#ffffff` | Label on accent fill |
| `--radius-pill` | `999px` | same | Floating-surface action buttons |

The existing primary kind uses `--button-accent-fill` (#b23300 in both schemes) and `--button-accent-ink`; the existing quiet kind uses `--button-neutral` and `--text`. Both use `--radius-pill`, 24 px minimum targets and space Tokens. Hover changes ink only. Menu items retain their menu semantics. This scoped exception supersedes the ink-only/no-control-radius rule within these floating surfaces and empty-view action rows; other controls keep it. The shared backdrop uses the existing `--scrim` in both schemes and never blurs. The Terminal Bubble retains its existing background-Agent treatment.

### Fork colour accents

An App running on a Fork (FK5977d) takes its Fork colour as the app accent (U130, Fork colour accent). Each `ForkColour` has its own set of the Tokens below, defined in `tokens.css` in a `[data-fork-colour="<colour>"]` block on the root; the live App sets no such attribute and keeps the rows of the Token table above. `--button-accent-fill` is the light `--accent` in both schemes; `--button-accent-ink` stays `#ffffff`. Each set is shades of one hue: the Hue column is the colour's hue angle, and the Dock icon plate tone of #5980 uses the same hue (within 6°), so icon and accent read as one colour. The orange row equals the live App's values, except that its hue is the existing plate hue.

| `ForkColour` | Hue | `--accent` light | `--accent` dark | `--button-accent-fill` | `--button-key-ink` | `--selected` light / hover | `--selected` dark / hover |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `red` | 355° | `#cb0011` | `#fe6a74` | `#cb0011` | `#fcd9dc` | `rgba(203,0,17,.07)` / `.10` | `rgba(254,106,116,.08)` / `.10` |
| `orange` | 17° | `#b23300` | `#fc6a3e` | `#b23300` | `#fbe2da` | `rgba(178,51,0,.07)` / `.10` | `rgba(252,106,62,.08)` / `.10` |
| `amber` | 38° | `#905b00` | `#fcbd4f` | `#905b00` | `#fcefd9` | `rgba(144,91,0,.07)` / `.10` | `rgba(252,189,79,.08)` / `.10` |
| `green` | 145° | `#007531` | `#4ffc97` | `#007531` | `#d9fce8` | `rgba(0,117,49,.07)` / `.10` | `rgba(79,252,151,.08)` / `.10` |
| `teal` | 175° | `#007168` | `#4ffcee` | `#007168` | `#d9fcf9` | `rgba(0,113,104,.07)` / `.10` | `rgba(79,252,238,.08)` / `.10` |
| `blue` | 215° | `#0057d1` | `#4f97fc` | `#0057d1` | `#d9e8fc` | `rgba(0,87,209,.07)` / `.10` | `rgba(79,151,252,.08)` / `.10` |
| `violet` | 268° | `#6200d1` | `#bd85fd` | `#6200d1` | `#e9d9fc` | `rgba(98,0,209,.07)` / `.10` | `rgba(189,133,253,.08)` / `.10` |
| `pink` | 328° | `#c40069` | `#fc4fac` | `#c40069` | `#fcd9ec` | `rgba(196,0,105,.07)` / `.10` | `rgba(252,79,172,.08)` / `.10` |

Contrast (D5), measured against `--ground`, `--sunken` and the selected band over each: `--accent` 4.5:1 text and 3:1 Glyph, white ink on `--button-accent-fill` 4.5:1, `--button-key-ink` on the fill 4.5:1, in light, dark and increased contrast.


### Terminal Tokens (U3517)

Terminal defaults use bundled Fira Code 6.2 (Light 300 regular and bold 700, with
browser-synthesized italic and bold italic; OFL in
`apps/desktop/public/fonts/fira-code/`). `--font-terminal` is
`"Fira Code", ui-monospace, "SF Mono", Menlo, monospace`. Only Terminal content
uses it; the rest of the App retains its existing type.
`--weight-terminal: 400` selects the bundled Regular face through xterm’s public
`fontWeight`; bold retains 700. Light 300 remains bundled for a saved choice (U6355).

The emulator, App Settings and Project zoom reset share `--text-terminal` (13 CSS
px, U6355). `--line-terminal` is xterm's unitless line-height multiplier (1.3: xterm multiplies the font's measured cell height, about 15 CSS px at 13 px, so 1.3 draws 20 CSS px rows at ratio 1 and 20.5 at ratio 2, inside U3517b's band as U6355 widens it to 18–21) and
`--letter-terminal` is extra cell tracking (0 CSS px, U4592 / #4627). U4456 uses Solo's
0.846 Terminal scale against its 13 px base; the 1.23 interface scale does not
apply. Rendered cell measurements are recorded in `docs/terminal-type.md`.

`--terminal-background`, `--terminal-foreground`, `--terminal-cursor`,
`--terminal-cursor-text`, `--terminal-selection`, `--terminal-selection-text`, and
`--terminal-{black,red,green,yellow,blue,magenta,cyan,white}` with their
`bright-` variants hold every emulator colour. CSS viewport/inset and X17 colour
replies consume the same columns. Dark uses U4456's neutral near-black ground, soft off-white text and dim grey
borders; the Ghostty dark reference is retired. Light retains the Tomorrow
companion (source in `scenarios/ui-terminal-type.md`).
Default text and App controls retain D5; reference ANSI cells and program-authored
colours have U3517c's explicit exception. No colour is brightened to meet a Check.


## Design-system pass requirements (U130–U137)

The elevation recipe is implemented; the remaining requirements below are specification policy until their implementation lands. The acceptance in `scenarios/ui-visual.md`, heading “Design-system pass acceptance (U130–U137)”, adds duties to D4, D7, D8, D9 and D10 without removing the existing Checks.

| Check | Additional requirement |
| --- | --- |
| D4 | Every enabled control answers a press with Token colour, opacity or scale by the first subsequent frame. A control unfilled at rest gains no hover or pressed ground. |
| D7 | A selected, focused or dragged item row has exactly one changed cue: text colour or one selected ground; combined states reuse the cue. |
| D8 | Rail, Todo, Pad and Terminal-tab first text starts 44 CSS px from its panel's left edge after tree indentation (U4898, U5147d); text and Glyph optical baselines agree within 1 CSS px. |
| D9 | Stylelint rejects importance, unowned px/ms/s/colours, selectors over two compounds and child combinators; no existing-hit allowlist. Duration and reduced-motion checks remain. |
| D10 | Floating surfaces share contact + ambient shadow layers and a 0.5 CSS px edge ring, replacing both old shadow Tokens and every consumer. App palette uses Radix light/dark scales plus the icon-orange accent. Rail and Shelf use native vibrancy, opaque under reduced transparency; centre, Terminal pixels and floating panels stay opaque. |

D10’s edge ring is not a control outline or focus ring. Native material is the sole new transparency exception for Rail/Shelf. No shader or WebGL background. Terminal ANSI remains U3517’s palette. Browser captures prove web rendering only; native material and launch cost require the implementation’s Mac observation. No new Token values, App seam names or native performance claims are established by this policy merge.

U134: neutral and semantic palette aliases use Radix Colors 3 light/dark scales. The App accent is icon orange, shades of the Dock icon plate #e8572a that pass D5: #b23300 light, #fc6a3e dark, including explicit appearance choices and increased contrast. No native accent delivery or fallback remains. Primary fills are #b23300 with white ink; dimmer inline keys use #fbe2da. Selection and existing shared-form rings use this orange family. Terminal ANSI and program-authored colours retain U3517.

## Shared form controls (U4382a)

U4382a supersedes the no-box and no-focus-ring rules above only for shared form controls: Field input/textarea, NumberInput, civil-date input, Select/Combobox picker, Checkbox, Switch and RadioGroup. Ark owns their behavior. Screens arrange fields; `ui/Field.css` and each control stylesheet own their paint. Frames use `--hairline-width` and `--form-border` (Radix gray 8); fields use `--form-ground`, Token padding and `--radius-control`. Checkbox marks use `--radius-chip`; radio and switch marks are round. Switch off uses `--form-off`, on uses `--accent`, and the thumb uses `--form-thumb` and checkbox checks use `--form-on-ink`.

Keyboard focus draws a two-pixel `--accent` outline with a two-pixel offset, including invalid fields. Invalid frames use `--red` with the supplied error below. Disabled fields keep readable `--disabled` text. D6 requires these rings; unrelated controls retain U3528. D8 allows these one-pixel frames in form-border, accent, red and disabled only on the listed shared control parts; other borders and all elevation restrictions remain unchanged. D2, D5 and D9 remain unchanged. U4382a's paired dark/light 1512×950 comparisons and U401’s D18 contact sheet are the exceptions to dark-only evidence.

U4464: empty-view actions reuse shared primary/quiet buttons in one centred horizontal row, with shortcuts inside. Rail order is New Agent ⌘N, New Workstream ⇧⌘N. Single-action and actionless views retain their behavior. U5163’s Open Doodles silhouettes use only `--doodle-ground`, cropped past their room’s bottom-right edge, beneath the message. The mix resolves on the scene container against the painted room: `--sunken` in the Rail and Shelf, `--ground` elsewhere. Scenes require a room at least 832 px tall and 32 px clearance below all content; otherwise none renders. Only the fixed primary fill/key ink retain the D3 exception.

U4685a/b: `tokens.css` paints an inward `--hairline-width` outline in `--accent` on the focused Terminal, Rail, Shelf or Drawer. CSS `:focus-within` follows actual focus immediately; Shelf also follows its tabs in the shared header. It changes no border, padding or dimensions and requests no fit or resize. A hidden Shelf paints nothing. Help and other dialogs take focus away, clearing the region indicator, and existing focus return restores it. Controls retain U3528 and shared forms retain U4382a. D2, D5 and D6 hold; region geometry and unobscured Terminal glyphs/caret are judged through the rendered U4685 observer.

U4687a interface text scale: the selected small/default/large step multiplies the shared 11–15 px interface type Tokens by 0.9/1/1.1. D2 accepts only those scaled steps; all spacing, contrast and control Checks still apply. Terminal typography and Project zoom are independent.
