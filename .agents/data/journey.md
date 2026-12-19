# First complete journey

User-selected goal: first Project → start Agents → understand Status → intervene → review results (`PRINCIPLES.md` P1/P3/P6 and `docs/wireframes.md`). Priority and dependencies live in GitHub Issues (`.agents/data/work.md`).

## What must work

| Stage | Evidence required |
|---|---|
| Enter | From `first-run`, choose a Project, create a Workstream, start its Door and reach the Thread via keyboard and pointer. Empty, starting, stopped and failure states explain the next action; failed calls preserve input. |
| Request | Ask the Door for one concrete action; observe it through the real Daemon and its tools, including the resulting Todo and outcome (not a seeded success). Direct Agent access remains available. |
| Understand | With ten Agents, distinguish working, blocked, needs-you, done and error without relying on colour; identify the selected Workstream and attention Agent. Routine progress does not interrupt. |
| Intervene | Select the requesting Agent's Terminal, answer with the vendor's control (A3564a), or enter an Agent directly, then observe it resume. Errors remain actionable; stopping a Door preserves its Workstream. |
| Review | Read the outcome and inspect resulting work from the Workstream; reopen the Project and find it again. |

## How a Builder closes a gap

For a UI or first-journey Issue, read the stage and existing scenarios first. Use `emil-design-eng` (and `animate` for motion); inspect the rendered App via `agent-browser` at `1512×950` (`set viewport 1512 950`) with the real harness and failure injection, capturing before/after interactions and D1–D10 readings. If a stage reveals missing behavior outside the Issue, file a bounded scenario + blocking work Issue instead of weakening acceptance.

## The viewport

One viewport: `1512×950` (fullscreen 14-inch MacBook Pro); everything fits with no clipping or overflow.

## The owner's visual taste

The owner wants a native macOS App, not a web page. A UI PR that breaks one of these is rejected by the critic and the review run, whatever else it proves:

- No outlines or boxes around controls or tabs.
- No hover background boxes; hover only changes text or icon colour (#2173). The owner: "i don't like these bg hovers boxes it - its bad - annoying in spaces - radiuses - and fully annoying not native feels weby".
- Radius only on floating panels: the bubble, menus, popovers (#2176).
- Settings only: each group of rows sits in one rounded inset box; this is the one exception to "No outlines or boxes around controls or tabs" and "Radius only on floating panels".
- Tabs: one flat Zed-style bar for Project and Terminal tabs (#2210). The owner: "the borders and design of the tabs is too annoying not elegant and not native - too bad".
- Floating panels are opaque with a shadow; no opacity slider (#2176). The owner: "we should remove the opacity feature remove it and add proper box shadow and padding and radius to the bubble".
- One Terminal bubble shows at a time, centred over the centre pane; roundup builds no splitting, tiling or bubble manager, since the Terminal itself (tmux or similar) handles splits (#2211). The owner: "we only need a resizer - terminals them selves could manage splitting and tiling not us".
- The Terminal bubble is a transient panel: open, it is the topmost layer and owns focus, and a press outside it minimises it (#2307). Its bar is a 32 px utility bar separated by a 1 px hairline, with zero outer padding, the title left-aligned, and trailing ink-only Minimise, Maximise/Restore and Close icon buttons (owner pick A, 2026-12-18, #10896). The owner: "the open bubble should have the highest zIndex".
- State is not an action (#2469). State tells what a thing is doing; actions are what you can do to it. State rides with the name (gap at most `--space-2`, no action between them). Actions group at the trailing edge, right of every state, at least twice the gap between two actions and never under `--space-3` from any state. The exceptions are the leading disclosure chevron and a native tick box whose value is the state.
- State never looks or behaves like a control: no button role, no tab stop, no pointer cursor, no hover wash, a box size unlike the row's icon buttons. Hover and focus never move, hide or swap it (a Terminal tab's status dot never turns into its ×). Every non-decorative KindGlyph and state count carries a state mark (`data-state`). This supersedes the bubble bar's status dot: its status is a Kind glyph beside the title. The owner: "the status indicator is too close to the actions - it's a state not an action".
- Every string answers the user (#3021). A rendered text node is one of: text the user typed; a name the user gave, or one that names the item elsewhere in the App; a time; a `GLOSSARY.md` user-label state with its KindGlyph; an error that names its cause and its fix; a control's label; a section head. No other text renders: no id, revision or storage key, no path of the open Project, no fallback label for an unmapped field (`Stored value`), no statement that roundup did not check something (`Original availability not verified`). The critic names each text node's kind on the seed; a node of no kind is a block.
- Every control changes something. Pressing a control in the seed changes what is on screen, calls an RPC or writes the clipboard. A control that would change nothing in that state does not render (with one revision, no `Inspect`). An item offers at most one `Copy`, which copies all its text.
- Typing moves nothing else. While the user types into a field whose saves succeed, no element outside that field mounts, unmounts or changes its text. Observer: type 20 characters with acknowledged saves; a MutationObserver on the App root, outside the field, records nothing.
- History is opt-in. Past changes, revisions and logs open collapsed, as one line with their count and a disclosure; entries render only after the user opens it. Each entry reads `<past-tense verb> <value> · <time>`, plus the actor when it is not the user (`Renamed to jbkhnj`, `Marked done`), never `Field: value`.
- A state is never a bare control word. No text node outside a control equals a control label from the App copy catalogue (`Done`, `Open`, `Copy`, `Discard`); section heads are exempt.
- Choosing from other items is a menu. Picking one item from a list of others (a blocker, an Agent, a Model) opens the shared `apps/desktop/src/ui/Combobox.tsx`: floating, anchored to its trigger, filtered by typing, closed by Escape with focus back on the trigger. It never expands the list inline in the page.
- Actions sit on their row. A row's text actions sit on the baseline of the row's first line, within 1 px.
- A modal's centre sits at the window's centre within 1 px on both axes; only `ui/Dialog.tsx` positions a modal (#3083).
- Rail chevrons and grips mirror the leading glyph column: each centres 24 CSS px from the Rail's inner right edge, within 1 px, as the Overview tile centres 24 px from its left edge (U5147a). Applies to a head whose `Scenarios:` line names U5147a, and to every head once origin/main meets it.
- A hairline separates Rail sections: one `--hairline-width` `--hairline` line centred in each gap between visible sections, within 1 px, spanning the Rail's inner width as the root Workstream divider (`.rail-root-divider`) does; none above the first section or below the last (U5147b). Applies to a head whose `Scenarios:` line names U5147b, and to every head once origin/main meets it.
- A Mode row carries no section mark: only the MODES head and New Mode draw `workflow` (U5147c). Applies to a head whose `Scenarios:` line names U5147c, and to every head once origin/main meets it.
- An empty view's scene is ground, never an object: one `--doodle-ground` silhouette under the message, anchored past its room's bottom-right corner and cropped by the room, never centred above the message, still, and drawn only in an empty room at least 832 px tall (U5163). Applies to a head whose `Scenarios:` line names U5163, and to every head once origin/main meets it.

- D1 (#3789, row interaction): a primary click selects a Todo, Pad or Rail row; Return or its Open button opens; double-click/F2 renames. A drag or rename gesture never opens. Apply U3789a to Shelf rows and owned-item leaves alike.
- D2 (#3789, Todo add): one key or click focuses one line; text plus Return files into the selected scope. Opening/typing never expands an owner group; only the field, accepted new row and newly nonempty destination group mount, with existing counts/empty feedback updated (U3789b).
- D3 (#3789, empty groups): an item group with zero items renders nothing; one scoped-list empty line is the only empty state, replaced by add while editing. Empty Rail destinations remain (U3789c).
- D5 (#3789, row rest): name plus at most one state glyph, failed > blocked > running > done; preserve native attention's non-colour distinction. Rail and Todo state glyphs always show, including idle, with sibling columns aligned and one shared Token indent step per depth (U4275a, U4335a). Rail quick icons show on hover, focus or selection (U4275b); other secondary facts/actions show on focus or selection; opacity in reserved space moves no row, with no display swap or !important in row action styles. Actionable failure feedback stays visible (U3789d).
- F3 (#3789, row budget): a focused/selected row exposes at most two controls including Open, checkbox and disclosure; at rest at most four state marks, with the one-glyph row rule stricter. Workstream/Agent Rail quick-action groups may exceed two controls on hover, focus or selection (U4275b). Todo Open remains visible at rest. A draggable row’s rightmost grip shows only while the row is hovered, holds keyboard focus, is selected or is the active drag source, by opacity in reserved space as D5's reveal does (U5147e; it applies to a head whose `Scenarios:` line names U5147e, and to every head once origin/main meets it). Applicable Todo completion/disclosure retain their focus/selection reveal and may coexist with both. Other draggable rows gain only their grip beyond the existing budget (U361, U3800a). Keep other actions in the native menu or opened destination (U3789d). These Issue labels do not rename the numbered design Checks.
- X1 (#3787, U3787a; amended by #4910): reversible Todo, Pad, bulk and Rail deletion runs immediately, without a deletion success bar, toast or hint. Focused-region ⌘Z restores the exact chosen work and ⇧⌘Z redoes it; native text/Terminal undo and redo retain ownership. The Edit menu names and enables the focused action; Help lists both chords. Empty histories do nothing. Confirm only an action whose effects cannot be undone; failures and refusals keep their existing originating failure/recovery surface.
- X2 (#3787, U3787b): every handled command chord appears in the menu bar with its current key and scope; menu and key run one identical action without taking editor or Terminal input.
- X3 (#3787, U3787c): content-row lists support ↑/↓, Home/End, type-to-select, ⌘A and ⇧/⌘-click; Escape cancels rename, restores the old text and returns focus without a rename call. Form pickers and tabs keep their library semantics.
- X4 (#3787, U3787d): prompt, path and name editing elements turn spellcheck, autocorrect and autocapitalize off, including conditionally opened fields.

## Calm screens (#3786)

At rest means actions and motion have settled, the pointer is outside rows, and menus/pickers/tooltips are closed; selection and requested panels may remain open. These owner taste lines are acceptance for U2539b in `scenarios/ui-worktree-changes.md`; this specification does not claim they are implemented. Owner taste D6 supplements the existing design-system D6 target/focus Check; it does not replace it.

- **D6:** primary navigation mounts at rest: Project tabs in the native overlay window bar beside the traffic lights, the Rail for an open Project, and the Terminal bar whenever the open Project has a Terminal (U4274a–c). Secondary header/footer facts mount only for existing changes, current native attention/error, or recovery from a current failure. Zero changed files mounts neither changes opener nor view; nonzero mounts one counted icon, opening the view on demand. Resource inspection and other secondary surfaces open on request; retain the Terminal portal host and lifetime. “Never show unnecessary info” applies to secondary facts, never to primary navigation.
- **F1:** each of the ten tasks below completes in at most three presses and has its working chord shown beside its action in the native menu bar. Count through the endpoint, including confirmation and selection.
- **F2:** each Agent's current Kind appears in at most three resting places in the active window, including separate aggregate summaries containing that Agent. A row's glyph/label/count together is one place. Different Agents remain separate facts; hidden DOM, closed menus and vendor output are excluded.
- **F4:** with an open Project, nothing selected and no requested secondary surface, mount Project tabs in the native window bar, the Rail, Ask and Needs you, including an empty Project; mount the Terminal bar whenever the open Project has a Terminal. New Terminal opens and focuses a shell in one action from this resting state (U4274c). Shelf, Drawer, history, resources and other inspection remain on demand. Current failure/recovery, window controls and the native menu bar remain available; direct Agent access and native attention continuation remain intact.

### Top ten tasks

Press counting: one chord, unmodified key or pointer activation is one press; `⌘K` followed by a letter is two. Text content and an exact unique target-name query are payload entry, recorded separately from navigation; every arrow, Tab, submit/confirm and menu activation counts. Do not pre-open a surface unless the Start column says it is open. Count until the acknowledged RPC or focus/selection/view endpoint, not merely until a picker opens. Each picker row below requires filtering by the exact unique authored name and Enter, no intervening navigation. More than nine possible targets must work; arbitrary targeting is not restricted to digit shortcuts. Repeat with Terminal focus where the action is App-scoped; respect modal/editor ownership.

| Task | Start → endpoint | Main baseline | Required path | Presses |
|---|---|---|---|---|
| Ask for work | open Project, draft text supplied → one acknowledged `ask.send` | `⌘/`, Enter: 2 | `⌘/`, Enter | 2 |
| Start an Agent | open Project, no modal → returned Agent selected, Terminal reachable | `⌘N`: 1 | `⌘N` | 1 |
| Open a Terminal | Workstream selected → new shell Bubble focused | `⌘T`: 1 | `⌘T` | 1 |
| Capture a Todo | open Project, title supplied → one acknowledged `todo.create` | configured quick-add, Enter: 2 | configured quick-add (initially `⇧⌘T`), Enter | 2 |
| Reach what needs you | Project with native attention → requesting Agent Terminal focused | `⌘K`, J: 2 | `⌘K`, J | 2 |
| Open work items | work items closed → current scope's list reachable | `⌘K`, B: 2 | `⌘K`, B | 2 |
| Open Inbox | Inbox closed → its attention list reachable | `⌘K`, I: 2 | `⌘K`, I | 2 |
| Hand a Todo to an Agent | Todo selected/focused → acknowledged `todo.assign` for chosen Agent | O, target click: 2; landing path below: 5 | `⌘K`, A, Enter after target query | 3 |
| Switch Project | eight open Projects → chosen Project active, its prior selection retained | tab click: 1; no Project-switch chord | `⌘K`, P, Enter after target query | 3 |
| Review changes | Agent selected, nonempty changed-file set → changed-file tree open | branch-control click: 1; no review chord | `⌘K`, C | 2 |

### Design-system pass taste (U130–U137)

Specification policy for the implementation in `scenarios/ui-visual.md`, “Design-system pass acceptance (U130–U137)”; these extend the existing Check numbers without retiring their current clauses.

- D4: an enabled control changes Token colour, opacity or scale by the first frame after a press. No new background on an unfilled control, including hover.
- D7: selected, focused and dragged rows differ from plain by exactly one cue, text colour or one selected ground. Combined states share it; no outline, shadow, weight or geometry cue.
- D8: Rail, Todo, Pad and Terminal-tab first text starts 44 CSS px from its panel's left edge after tree indentation (U5147d; it applies to a head whose `Scenarios:` line names U5147d, and to every head once origin/main meets it); name and Glyph optical baselines differ by at most 1 CSS px.
- D9: Stylelint rejects `!important`, raw px/ms/s/colours outside `tokens.css`, selectors over two compounds and child combinators. Importance and selector rules include `tokens.css`; fix all existing hits without allowlists.
