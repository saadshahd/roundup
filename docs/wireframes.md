# Wireframes

ASCII, mouse-first. The corrections below win over anything drawn.

**How it looks is `docs/design-system.md`.** These drawings fix what each screen holds and where. They are monochrome and borderless because ASCII is. The App is not: where a drawing or a rule below says "the only ink", "no borders drawn" or "grey", the design system's Tokens, surfaces and Kind tones apply. The Glyph set, the visibility rule and the layout stand.

## Visibility rule

A detail is visible by default iff not seeing it blocks an action the user must take; otherwise it appears on interaction.

Applied corrections (the drawings predate some of them):

- **Live line** (right-aligned on the rail row's own line, U46) is hidden by default. It shows on hover or selection, and unprompted when kind is `blocked`, `needs-you` or `error`. Every wireframe draws it on every row for illustration only.
- **Provenance letter** (last toucher) shows on hover or selection only. Every wireframe draws it always-on for illustration only.
- Removed from earlier drafts: sparkline column, `lead→` arrows, separate prompt row, band above the prompt, Overview grid, command palette and shortcuts (superseded: U30, U32 and U33 in `scenarios/ui.md` add chords).
- Collapsed by default: done todos and agents, pad bodies, detail, history, inbox.

## Ink vocabulary (one set on every screen; colours and tones as `docs/design-system.md` sets them)

```
STATUS   one glyph per row = most urgent Kind. The same six marks are used in rail, shelf, inbox, history.
  ●  needs-you   ┐ Ink. In these drawings the name is in CAPITALS
  ✕  error       ┘ to stand for Ink; the app never uppercases.
  ⏸  blocked
  ○  working
  ·  idle        (for todos: open, nobody on it)
  ✓  done        folds into one "✓ n done" line

TREE
  indent 2   child of the row above. Nesting is shown by indent only, never by a box.
  ▾          plain Group with no Agent behind it; promoting replaces ▾ with a status glyph
  ───        drop target while dragging; its left end is the depth the row lands at
  ›          selected row (a faint grey band in the app)

PADS AND PROVENANCE
  ◈  ◇       agent-owned / yours; click the glyph to flip it
  A  a       last toucher wrote (bold) / only read (light). Y / y = you.

OTHER
  │          where the terminal's own background starts (a change of ground, not a drawn rule)
  ▪          this module owns this hook (extensions)
  > █        claude's own prompt inside the xterm; nothing else in the app takes typed input
  Stop, Close, History, Export .md, Promote   right-aligned sentence-case words = click targets, light grey (`docs/design-system.md`, "Text case")
  ci red     a Chip: light text after the name, no pill, never changes the glyph
  toast      one dim line at the window's top right, for extension errors only
```

## Screen 1 — Main workspace

Three columns, told apart by surface and space (`docs/design-system.md`). Rail left, terminal centre at full height, shelf right (todos over pads), open by default. Widths: Rail 20% (252 to 320 px), Shelf 14% (160 to 280 px), terminal at least 690 px (80 columns); under 1102 px the shelf moves under the rail (U23, U24).

```
roundup   payments-api                                                                     inbox 4

  ○ checkout                    │ auth-refactor  working 12m       stop │ todos                  +
    planning: split #7 into th… │                                       │ ○ #3 refresh tokens    A
›   ○ auth-refactor             │ > [from checkout 14:02] rebase on     │ ○ #4 migrate users     R
      editing src/auth/token.ts │   main once #4 lands                  │ ⏸ #5 session store     s
    ○ token-tests               │                                       │      waits on #4
      vitest auth/  42 of 118   │ Read src/auth/refresh.ts              │ ⏸ #10 session tests    t
    ⏸ session-store             │ Update src/auth/token.ts   +14 -6     │      waits on #5
      waits on #4 migrate       │   rotateRefresh() now returns         │ ○ #7 split checkout    C
  ▾ migrate                     │   { token, expiresAt }                │ · #6 rate limits       y
    ○ rename-cols               │ Bash pnpm vitest auth/token           │ ✓ 9 done
      writing 0042_rename.sql   │   18 passed                           │
    · backfill                  │ Update src/auth/session.ts  +3 -1     │ pads                   +
      idle 6m                   │ Read src/auth/token.test.ts           │ ◈ auth-notes           A
  ○ gateway                     │                                       │ ◈ migrate-plan         r
    reading routes/v1/*.ts      │                                       │ ◈ fixtures-log         W
  ○ webhooks                    │                                       │ ◇ release-checklist    Y
    replaying 120 fixtures      │                                       │
  ○ docs                        │                                       │
    writing docs/auth.md        │                                       │
  · perf-probe                  │                                       │
    idle 22m                    │                                       │
  ○ fix-refresh-race            │                                       │
    reading src/auth/token.ts   │                                       │
  ✓ 2 done                      │                                       │
                                │                                       │
  + Workstream                  │ > █                                   │
```

Detail, a pad, history and the inbox open by widening leftward over the terminal. The terminal is never resized, so Claude's screen does not reflow; the rail stays visible. Clicking the sender tag `[from checkout 14:02]` flips that Route between auto and drop.

### Screen 2 — One agent needs you and one has errored, among 12 agents
```
roundup   payments-api                                                                     inbox 4

  ○ checkout                    │ auth-refactor  working 12m       stop │ todos                  +
    planning: split #7 into th… │                                       │ ○ #3 refresh tokens    A
›   ○ auth-refactor             │ > [from checkout 14:02] rebase on     │ ○ #4 migrate users     R
      editing src/auth/token.ts │   main once #4 lands                  │ ⏸ #5 session store     s
    ○ token-tests        ci red │                                       │      waits on #4
      vitest auth/  42 of 118   │ Read src/auth/refresh.ts              │ ⏸ #10 session tests    t
    ⏸ session-store             │ Update src/auth/token.ts   +14 -6     │      waits on #5
      waits on #4 migrate       │   rotateRefresh() now returns         │ ○ #7 split checkout    C
  ▾ migrate                     │   { token, expiresAt }                │ · #6 rate limits       y
    ○ rename-cols               │ Bash pnpm vitest auth/token           │ ✓ 9 done
      writing 0042_rename.sql   │   18 passed                           │
    · backfill                  │ Update src/auth/session.ts  +3 -1     │ pads                   +
      idle 6m                   │ Read src/auth/token.test.ts           │ ◈ auth-notes           A
  ● GATEWAY                     │                                       │ ◈ migrate-plan         r
    asks: keep v1 routes?    4m │                                       │ ◈ fixtures-log         W
  ✕ WEBHOOKS                    │                                       │ ◇ release-checklist    Y
    exited 137, out of memory   │                                       │
  ○ docs                        │                                       │
    writing docs/auth.md        │                                       │
  · perf-probe                  │                                       │
    idle 22m                    │                                       │
  ○ npm run dev                 │                                       │
    ready on :3000              │                                       │
  ✓ 2 done                      │                                       │
                                │                                       │
  + Workstream                  │ > █                                   │

  tidy-sort  rail.sort threw, skipped
```
The glyph column is one vertical scan line, and only two of the 12 rows carry ink; the order stays manual and nothing jumps. `ci red` is a chip added by the ci-watch module's agent.status hook: CI has failed, but the glyph stays ○. The dim toast reports a hook that threw and was skipped, so the rail kept its order.

### Screen 3 — Inbox drawer
```
roundup   payments-api                                                                     INBOX 5

  ○ checkout                    │ auth- │ inbox                                              close
    planning: split #7 into th… │       │
›   ○ auth-refactor             │ > [fr │ time   from           item
      editing src/auth/token.ts │   mai │ 14:33  token-tests    ● pending for auth-refactor
    ○ token-tests        ci red │       │                         "refresh race: add a mutex?"
      vitest auth/  42 of 118   │ Read  │                         deliver   drop   always deliver
    ⏸ session-store             │ Updat │ 14:22  auth-refactor  ◈ auth-notes changed, +12 lines
      waits on #4 migrate       │   rot │ 14:20  checkout       3 messages, last "split #7 in 3?"
  ▾ migrate                     │   { t │ 14:05  token-tests    "refresh race is flaky, see pad"
    ○ rename-cols               │ Bash  │ 13:58  webhooks       ◈ fixtures-log changed, +40 lines
      writing 0042_rename.sql   │   18  │ 13:52  lint-fix       · #6 rate limits unblocked
    · backfill                  │ Updat │ 13:40  docs           2 messages, last "auth.md drafted"
      idle 6m                   │ Read  │
  ● GATEWAY                     │       │
    asks: keep v1 routes?    4m │       │
  ✕ WEBHOOKS                    │       │
    exited 137, out of memory   │       │
  ○ docs                        │       │
    writing docs/auth.md        │       │
  ✓ 2 done                      │       │
                                │       │
  + Workstream                  │ > █   │
```
- The drawer slides in from the right edge, over the shelf and the terminal; the rail stays visible.
- The badge counts rows that are new since the drawer was last opened (the top 5) and is inked while anything is pending.
- Pending rows never fold, because each needs its own drop. Other repeats from one sender fold.
- Clicking a `from` name flips that route between auto and drop.

### Screen 4 — Todos (list, blockers, dependency, detail with provenance)
```
roundup   payments-api                                                                     inbox 4

  ○ checkout                    │ auth- │ todos                                     + todo   close
    planning: split #7 into th… │       │
›   ○ auth-refactor             │ > [fr │   ○ #3  refresh tokens            auth-refactor  A
      editing src/auth/token.ts │   mai │   ○ #4  migrate users table       rename-cols    R
    ○ token-tests        ci red │       │ › ⏸ #5  session store on redis    session-store  s
      vitest auth/  42 of 118   │ Read  │          waits on #4 migrate users table
    ⏸ session-store             │ Updat │   ⏸ #10 session tests             token-tests    t
      waits on #4 migrate       │   rot │          waits on #5 session store
  ▾ migrate                     │   { t │   ○ #7  split checkout flow       checkout       C
    ○ rename-cols               │ Bash  │   · #6  rate limits                              y
      writing 0042_rename.sql   │   18  │   ✓ 9 done
    · backfill                  │ Updat │
      idle 6m                   │ Read  │ #5  session store on redis                 ⏸ blocked 40m
  ● GATEWAY                     │       │ on          session-store
    asks: keep v1 routes?    4m │       │ waits on    #4 migrate users table      ○ rename-cols
  ✕ WEBHOOKS                    │       │ blocks      #10 session tests           ⏸ token-tests
    exited 137, out of memory   │       │             + blocker
  ○ docs                        │       │ created     you 13:10
    writing docs/auth.md        │       │
  · perf-probe                  │       │ Move the session cache from memory to redis.
    idle 22m                    │       │ Keep the TTL from src/auth/token.ts (pad auth-notes).
  ○ npm run dev                 │       │
    ready on :3000              │       │ last  s  session-store read 14:12                history
  ✓ 2 done                      │       │
                                │       │
  + Workstream                  │ > █   │
```
A dependency is written as a sentence, not drawn as an arrow, and it uses the rail's own words ("waits on #4"). In the detail, each blocker shows its own live glyph. The letter at the end of a row is the last toucher.

### Screen 5 — Pads
```
roundup   payments-api                                                                     inbox 4

  ○ checkout                    │ auth- │ pads                                       + pad   close
    planning: split #7 into th… │       │
›   ○ auth-refactor             │ > [fr │ › ◈ auth-notes          auth-refactor   14:22    A
      editing src/auth/token.ts │   mai │   ◈ migrate-plan        rename-cols     13:50    r
    ○ token-tests        ci red │       │   ◈ fixtures-log        webhooks        13:58    W
      vitest auth/  42 of 118   │ Read  │   ◇ release-checklist   you             12:10    Y
    ⏸ session-store             │ Updat │   stored in app                       store as .md files
      waits on #4 migrate       │   rot │
  ▾ migrate                     │   { t │ ◈ auth-notes   owned by auth-refactor         export .md
    ○ rename-cols               │ Bash  │
      writing 0042_rename.sql   │   18  │ ## refresh rotation
    · backfill                  │ Updat │ - rotate on every use; old token valid 30 s
      idle 6m                   │ Read  │ - race: two refreshes within 5 ms, see #3
  ● GATEWAY                     │       │ - TTL lives in src/auth/token.ts, not config
    asks: keep v1 routes?    4m │       │
  ✕ WEBHOOKS                    │       │ ## open
    exited 137, out of memory   │       │ - keep v1 /token route? gateway is asking you
  ○ docs                        │       │
    writing docs/auth.md        │       │ last  A  auth-refactor wrote 14:22               history
  · perf-probe                  │       │
    idle 22m                    │       │
  ○ npm run dev                 │       │
    ready on :3000              │       │
  ✓ 2 done                      │       │
                                │       │
  + Workstream                  │ > █   │
```
Clicking ◈ makes a pad yours (◇). `store as .md files` flips the project-wide setting, which is the same switch as in Project settings. `Export .md` writes one file, whatever that setting is.

### Screen 6 — New agent or new terminal
```
roundup   payments-api                                                                     inbox 4

  ○ checkout                    │ new-agent  idle  just now        stop │ todos                  +
    planning: split #7 into th… │                                       │ ○ #3 refresh tokens    A
    ○ auth-refactor             │ Claude Code 2.1.4                     │ ○ #4 migrate users     R
      editing src/auth/token.ts │ ~/repos/payments-api                  │ ⏸ #5 session store     s
    ○ token-tests               │                                       │      waits on #4
      vitest auth/  42 of 118   │                                       │ ⏸ #10 session tests    t
    ⏸ session-store             │                                       │      waits on #5
      waits on #4 migrate       │                                       │ ○ #7 split checkout    C
  ▾ migrate                     │                                       │ · #6 rate limits       y
    ○ rename-cols               │                                       │ ✓ 9 done
      writing 0042_rename.sql   │                                       │
    · backfill                  │                                       │ pads                   +
      idle 6m                   │                                       │ ◈ auth-notes           A
  ○ gateway                     │                                       │ ◈ migrate-plan         r
    reading routes/v1/*.ts      │                                       │ ◈ fixtures-log         W
  ○ webhooks                    │                                       │ ◇ release-checklist    Y
    replaying 120 fixtures      │                                       │
  ○ docs                        │                                       │
    writing docs/auth.md        │                                       │
  · perf-probe                  │                                       │
    idle 22m                    │                                       │
  ○ npm run dev                 │                                       │
    ready on :3000              │                                       │
› · new-agent                   │                                       │
    waiting for first prompt    │                                       │
  ✓ 2 done                      │                                       │
                                │                                       │
  + Workstream                  │ > █                                   │
```
```
after ⌘T, a bubble                after the first prompt

┌ zsh  running  ─ transparency ─┐   › ○ fix-refresh-race
│ ~/repos/payments-api $ █      │       reading src/auth/token.ts
└──────────────────── minimise ✕┘
```
The pinned line holds one add, `+ Workstream`. Inside a Workstream its group ends with an icon button, `Add Agent` (a `plus` mark, no text). It is one click. The row appears inside that Workstream (`⌘N` keeps its parent rule: the selected group or Door, else the root); `⌘T` opens a Terminal as a bubble over the centre pane (U164, U165): the user moves, resizes, minimises and fades it, and it is never a Rail row. Claude starts and focus moves to its terminal. There is no form and no prompt box. The agent's name comes from its first prompt; double-click to rename.

### Screen 7 — Door: group, promote, drag to nest / unnest / reorder, Door stopped
```
1  group (default)                2  promoted, one click            3  drag perf-probe: nest

▾ migrate              promote    ○ migrate                         ○ migrate
  ○ rename-cols                     assigning #4 to rename-cols       assigning #4 to rename-cols
    writing 0042_rename.sql         ○ rename-cols                     ○ rename-cols
  · backfill                          writing 0042_rename.sql           writing 0042_rename.sql
    idle 6m                         · backfill                        · backfill
· perf-probe                          idle 6m                           idle 6m
  idle 22m                        · perf-probe                        ────────────  · perf-probe
                                    idle 22m

4  drag backfill: unnest          5  drag perf-probe: reorder       6  Door stopped

○ migrate                         ──────────────  · perf-probe      ✓ migrate
  assigning #4 to rename-cols     ○ migrate                           stopped 14:40
  ○ rename-cols                     assigning #4 to rename-cols     ○ rename-cols
    writing 0042_rename.sql         ○ rename-cols                     writing 0042_rename.sql
──────────────  · backfill            writing 0042_rename.sql       · backfill
· perf-probe                        · backfill                        idle 6m
  idle 22m                            idle 6m                       · perf-probe
                                                                      idle 22m
```
`promote` is a light word that appears on hover. Promoting gives the group a status glyph and a live line and leaves the children alone. The left end of the drop line sets the depth; drag sideways to change it. A stopped Door stays in place as ✓, and its children move up one level and keep running.

### Screen 8 — Provenance history for one item
```
roundup   payments-api                                                                     inbox 4

  ○ checkout                    │ auth- │ history of #5 session store on redis               close
    planning: split #7 into th… │       │
›   ○ auth-refactor             │ > [fr │                13:00     13:30     14:00     14:30
      editing src/auth/token.ts │   mai │ you               Y
    ○ token-tests        ci red │       │ checkout               C      C
      vitest auth/  42 of 118   │ Read  │ session-store            sS     s  s s s
    ⏸ session-store             │ Updat │
      waits on #4 migrate       │   rot │ time   who            item
  ▾ migrate                     │   { t │ 14:12  session-store  4 reads, 13:50 to 14:12
    ○ rename-cols               │ Bash  │ 13:46  checkout       wrote  + waits on #4
      writing 0042_rename.sql   │   18  │ 13:31  session-store  wrote  claimed it
    · backfill                  │ Updat │ 13:30  session-store  read
      idle 6m                   │ Read  │ 13:24  checkout       wrote  on: session-store
  ● GATEWAY                     │       │ 13:10  you            wrote  created
    asks: keep v1 routes?    4m │       │
  ✕ WEBHOOKS                    │       │
    exited 137, out of memory   │       │
  ○ docs                        │       │
    writing docs/auth.md        │       │
  · perf-probe                  │       │
    idle 22m                    │       │
  ○ npm run dev                 │       │
    ready on :3000              │       │
  ✓ 2 done                      │       │
                                │       │
  + Workstream                  │ > █   │
```
Each lane plots every touch (capital = wrote, small = read), and the rightmost mark is the letter shown at the end of the row in the shelf. The log below uses the inbox's grammar (time, who, item) and folds repeats. Click a `wrote` row to see its diff.

### Screen 9 — Extensions (settings window)
```
roundup settings                                                            project   › extensions

extensions   ~/.roundup/extensions   hot-reload on save                                 reload all

               agent           rail          ui     tool  bus    provenance
module         status classify group   sort  render call  route  render
ci-watch       ▪                             ▪                                loaded 14:02
pr-chip                                      ▪                   ▪            loaded 11:20
auto-group            ▪        ▪                                              off
TIDY-SORT                              ✕                                      threw 14:31
  TypeError: a.since is undefined   index.js:14   skipped 37 calls            reload   off
route-guard                                         ▪     ▪                   loaded 09:15

  open folder
```
This is a separate macOS settings window. Rows are modules in `next` order (drag to reorder) and columns are the eight hooks; ✕ marks the hook that threw. Only the failing module carries ink.

### Screen 10 — Project settings (pad storage, delivery routes)
```
roundup settings                                                            › project   extensions

payments-api   ~/repos/payments-api

pads
  storage         in app            store as .md files
                  as files they live in <data>/projects/<key>/pads/<name>.md
  export          all 4 pads as .md

delivery between agents
  default         auto-inject when the receiver next goes idle, tagged [from sender]

  from            to                delivery      set by
  any             any               auto          default
  token-tests     auth-refactor     drop          you 14:30
  gateway         any               drop          route-guard
  + route
```
One click on a `delivery` value flips it between auto and drop, and `set by` records who decided.

### Screen 11 — First run, empty
```
roundup

                                │                                       │
  workstreams and agents        │                                       │ todos
  appear here, one per row,     │ open a folder to start                │ agents add them as they
  nested by indent              │                                       │ plan; so can you
                                │ ~/repos/payments-api                  │
                                │ ~/repos/web-app                       │ pads
                                │ choose folder…                        │ ◈ agent notes
                                │                                       │ ◇ yours
                                │                                       │
                                │ claude 2.1.4  /opt/homebrew/bin       │
                                │                                       │
  + Workstream                  │                                       │
```
Each region is labelled in place with what will live there; there is no tutorial. No terminal exists until the first agent does. If claude isn't installed, that line becomes the only ink in the window: `✕ CLAUDE NOT FOUND, install Claude Code`.


## Decisions the drawings left open (recommendations accepted by "go")

1. A collapsed Group shows its most urgent child's glyph and ink plus a light child count; expanded, only ▾.
2. Done Agents fold into one `✓ n done` line per tree level after 10 minutes; a click unfolds them.
3. Off-screen exceptions get one pinned inked line (`● 1 below`) that scrolls to the row on click. The rail never reorders.
4. Background attention = Dock badge (needs-you + error count) only by default; a macOS State alert appears only for a state the owner turned on (`scenarios/ui-state-alerts.md`).
5. Each Agent gets a unique fixed initial at spawn (first letter of its name not yet taken in the Project). `Y` is reserved for the user; hovering a letter shows the full name.
6. The Inbox excludes auto-delivered agent↔agent traffic. It holds Messages to the user, unblocked Todos and changed Pads. Pending Messages show in the Rail's inbox state, never as a hold.
7. `agent.status` and `agent.classify` may return labels and Chips only, never `kind`. The built-in classifier owns it.
8. A user's Route click wins over any `bus.route` Hook; `set by` shows who decided.
9. A Pad's owner may rewrite it; everyone else may only append. Appends count as writes in Provenance.
10. File-backed Pads live in the Project and are not auto-ignored; flipping back to app-only re-imports.
11. Rows nest only under Groups and Doors; nesting never silently promotes.
12. Worktree-per-agent is a per-Project default, off, with no choice at spawn time.
13. The Shelf follows the Rail selection: Overview groups all Project items by Workstream and maker, with Unassigned last and folded; a Workstream lists its Home’s items, an Agent its own, and a Terminal its owner’s view (U2744a; `PRINCIPLES.md` P6). There is no filter control.


## Accepted product direction: Workstreams, Doors and Sketches

Accepted by the user on 2026-10-04. This is the product destination, not a claim that the current App implements it. Implementation keeps the existing glossary and contracts until scoped scenarios change every affected caller together.

- **Workstream** organizes the work and holds its Agents, Todos, dependencies and Sketches, so the user can understand one topic in one place.
- **Door** is the Workstream's coordinating Agent, with a system prompt tuned to the Door role. Every Workstream has exactly one Door: one place to ask for work, coordinate its Agents and read the outcome. Direct access to an Agent remains available (P1).
- **Todos** are created by Agents as well as the user; their dependencies are managed in the Workstream, so what is blocked and what can happen next stay beside the work.
- **Todo comments** each contain one concise, readable line of durable information that every future viewer needs. Reduction must preserve all of that information; a progress transcript or a shorter line that loses meaning does not qualify.
- **Sketches** replace Pads as the product concept. The user and Agents can create rich Markdown containing Mermaid diagrams or tldraw visuals, so written and drawn thinking stay together.

These choices supersede decision 11's Group/Door framing for a Workstream: its Door is mandatory, and Workstreams never nest: a Workstream is one Door with Agents nested under it, to any depth (A26, decided 2026-10-10). They supersede decision 13's Home-based organization with Workstream-based organization; the whole-Project view is not decided here. They supersede decision 9's Pad-only framing, but do not decide Sketch rewrite/append rights; current Pad permissions still govern the implementation. Decision 10 describes existing Pad storage, not a chosen Sketch storage design. The drawings above remain evidence of the earlier design, not competing instructions for the new destination.

### Capability matrix and next proof

Current evidence is the source at `bbf26a4ee51c75cf4ef3584c2b12b8efe5bd8e49`; a scenario is an intended behavior, not evidence that every clause has shipped.

| Capability | Desired behavior | Observed foundation | Gap and next observer |
|---|---|---|---|
| Workstream | One topic holds its work. | Rail nodes have `parent` and `meta`; Todos have a Home, a Workstream or the Project root, and Pads have no Workstream field ([RailNode](../packages/contracts/generated/agent/RailNode.ts), [Todo](../packages/contracts/generated/todo/Todo.ts), [Pad](../packages/contracts/generated/pad/Pad.ts)). | Specify membership and movement; prove that selecting a Workstream shows its work and a move preserves it. |
| Door | Exactly one coordinating Agent per Workstream, using a system prompt tuned to the Door role. | Groups and Doors exist in the Rail; the current first-run path opens a Project ([Rail](../apps/desktop/src/rail/Rail.tsx), [FirstRun](../apps/desktop/src/app/FirstRun.tsx)). [Awareness E1–E5](../scenarios/awareness.md) specifies Brief and context foundations. | Specify creation, prompt tuning and recovery; prove one Door starts and coordinates work in its Workstream without making the user route between Agents. |
| Todos and dependencies | User/Agent creation and dependency management in the Workstream. | Todo carries creator and blockers; the Shelf and Drawer render them ([Todos](../apps/desktop/src/todos/Todos.tsx), [TodoDrawer](../apps/desktop/src/todos/TodoDrawer.tsx)); [T3–T4](../scenarios/todos.md) define unblocking and cycle rejection. | Specify Workstream scope; prove creation, blocking and unblocking within it. Cross-Workstream dependencies remain undecided. |
| Durable Todo comments | One readable line preserves everything future viewers need. | Todo has title/body, but no comments field ([Todo](../packages/contracts/generated/todo/Todo.ts)); current detail is in the Drawer. | Specify comment creation and preservation; review examples that retain a decision, its reason and necessary evidence without transient chatter. |
| Markdown Sketch | User/Agent creation, rich Markdown and Mermaid. | Pads store text and ownership; source and rich editors exist ([Pad](../packages/contracts/generated/pad/Pad.ts), [PadEditor](../apps/desktop/src/pads/PadEditor.tsx), [PadRichEditor](../apps/desktop/src/pads/PadRichEditor.tsx)). | Specified: a Sketch is a Pad with Mermaid blocks, one live-preview surface with no view modes (U147, U148, [ui-rail](../scenarios/ui-rail.md)). Implement and prove create/edit/reopen with text and diagram intact. |
| Drawing in a Sketch | User/Agent creation and editing of drawings within rich Markdown. | The current Pad contract holds text only; the desktop dependencies contain no canvas ([package](../apps/desktop/package.json)). | Specified: a Drawing is an `excalidraw` fenced block, with Excalidraw (MIT) chosen over tldraw for its licence (U149, [ui-rail](../scenarios/ui-rail.md)). Implement and prove the visual survives creation, editing and reopening. |
| App polish | Coherent layout, typography, spacing, controls, focus and interaction. | User judgment, 2026-10-04: minimally functional, not polished. U86 is a partial icon and target repair. | Apply the existing [design-system checks](design-system.md) to the full interaction; before/after rendering and keyboard/pointer proof must demonstrate the improvement. |

### Roadmap and decisions still open

1. Deliver one vertical Workstream/Door slice: create a Workstream, enter its Door and complete one coordinated action. Define its scenario and observer, then align glossary, contracts, behavior and UI in that work.
2. Extend it with Workstream-scoped Todos, dependencies and durable comments, with polished keyboard and pointer interaction.
3. Add Sketches with rich Markdown and Mermaid or Drawing visuals; settle representation, permissions and storage through scoped implementation and create/edit/reopen proof.

Cross-Workstream dependencies, Sketch embedding, storage and editing rights, and retention of the whole-Project view remain open. No implementation row is ready until it has a scenario and an observer. Assign that work as `; keep accepted product choices and their reasons here.

### Pad colour

Pad formatting: use GitHub callouts for information the user must not miss: > [!NOTE], > [!TIP], > [!IMPORTANT], > [!WARNING], > [!CAUTION], followed by quoted body lines.
Use text colour and highlight sparingly. Canonical inline Pad forms are <span data-pad-color="blue">text</span> and <mark>text</mark>; colours are blue, green, purple, red and amber.
Combine them as <mark><span data-pad-color="blue">text</span></mark>. Remove only the colour wrapper for Default, or only the mark wrapper to clear highlight, retaining other inline formatting.
Keep fenced-code language labels for syntax colour. These inline Pad wrappers are permitted; never write an HTML file.
