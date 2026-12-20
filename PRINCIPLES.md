# Principles

Every design and UX choice serves these. A PR body names the ids it serves; the Reviewer answers each gate from the diff, and every answer must be "no" (a goal's gate is advisory).

New capabilities in P11–P12 remain goals until their behavioral observers pass. Their gates apply to changed paths; an unrelated existing gap is not a new regression. A policy merge alone delivers none of these features.

## P1 Single front door

The Workstream organizes the work; its Door is the default coordinating Agent the user speaks to, and the Thread is that conversation, not another container. The Door breaks objectives down, routes work, absorbs Agent chatter and gives one summary when the work settles; these remain goals until their observers pass. A Mode is an Agent with a saved first prompt that the user can explicitly restart on that same Agent, at the Project root or directly under the root Agent that started it (A7494a). It has no Door role or automatic coordination: it uses ordinary Agent tools on demand, and any Agents it starts remain ordinary Agents nested beneath it in the Rail. The user owns the Mode and its children. The Door is the default, never the only way in: the user can always type into any Agent, and a Message to an Agent never writes to its Terminal, so the user's typing is never interleaved with one.

- Gate: does a path make the user address an Agent instead of the Thread to start, route or read work; make an Agent reachable only through the Thread; or let a Message write to an Agent's Terminal?
- Observer: work started, routed and finished through the Thread alone; a Message to an Agent reaches the Claude inbox with zero Terminal writes, and stays pending until the transcript receipt (B3563c).

## P2 Worktree isolation (goal)

Concurrent Agents never share a working directory: each commits in its own worktree and lands only when done. The Project default is still off (`docs/wireframes.md`, decision 12).

- Gate: can two `working` Agents share one cwd?
- Observer: spawn two Agents, compare cwds.

## P3 Cards over chatter

Agents run in the background until they cannot continue; the only interruption is a native request (a question or permission prompt), or a State alert the owner turned on for a state (`scenarios/ui-state-alerts.md`; off by default), shown in the requesting Agent's own Terminal, and answering it there resumes the Agent. A native request makes its Agent `needs-you`; roundup keeps no record of it and draws no answer form. So does a stop whose last message asks the user something (`scenarios/stop-needs-you.md`), the user's reply being the next prompt in that Agent's Terminal. Every `needs-you` Agent's attention entry opens that Agent's Terminal. A CI Agent's Terminal is read-only. A step that needs you ends, and hum asks on the Todo's thread. Your answer reaches the Agent as a Message when the step resumes. A knock on a shared Workstream makes its Door `needs-you`. Its attention entry opens the knock sheet: the one answer form roundup draws, because only your attested click may accept a guest.

- Gate: does anything but a native request or an owner-enabled State alert interrupt the user (a bell, an OS alert with its choice off, Ink on a routine Kind), can native attention fail to lead to the requesting Terminal and its continuation, or does routine progress yield `needs-you`? Can anything but the owner App's attested click accept a knock?
- Observer: replay `spikes/hooks-state/*.jsonl`: routine transitions raise no attention, each `needs-you` raises one attention entry that opens its Agent's Terminal (A3564a, A3564e).

## P4 Black-box harness

A vendor tool is an opaque PTY process, run with the login and gateway the user configured. roundup never supplies, removes or hides the user's credentials. It extends the user's settings and environment with its own hooks, tools and rules; A15's nested-run markers and LC2's named lean-profile exclusions are the only implicit exclusions. An Adapter has three seams: spawn in a worktree and PTY; fold Observations into a Kind; inject input and reap the exit.

- Gate: does code outside `crates/agents/<vendor>/` read a vendor string, environment variable or API; does a launch replace the user's setup, discard an unnamed setting or environment variable, or change credentials; or does `AgentAdapter` gain a fourth seam?
- Observer: the trait diff; a `loop/rules.sh` check beside `vocab`; A3507a's launch-fixture guard and A3507e's gateway observation (`scenarios/agents.md`).

## P5 Explicit landing

An Agent never pushes the shared branch: its changes rebase, pass `check` and fast-forward. A dropped or rejected Agent leaves no worktree and no branch. A CI Agent's change may land through a pull request where the repo requires one.

- Gate: does a path write `main` other than rebase, green `check`, fast-forward; or does a rejected Agent leave an entry in `git worktree list` or `git branch`?
- Observer: both lists compared before spawn and after reject.

## P6 A Workstream holds its work

A Workstream holds its Door, Agents, Terminals, Todos, dependencies and Sketches, and survives its Door stopping. Each item has one Home the user can change at any time; the Door places the children it makes, and the user's move always wins. An item moved out of a shared Workstream leaves every guest's reach at once. Workstream-scoped Todos and Sketches are required product work; the Project-wide Shelf does not satisfy this goal.

- Gate: does a new kind of item lack a Home the user can change, or does an Agent's placement override the user's?
- Observer: one item of each kind made in Home A, moved to B, found only in B, the move in Provenance.

## P7 A bound folds, never deletes (goal)

Every cap roundup puts on what a Door or the user reads shortens it by folding older Messages into one; it never makes them unreadable. A Message that stands for others names their ids, and each stays readable through `message.get` by whoever could read it before, so the reader can always open what a summary stands for.

- Gate: does a cap, merge or rollup make a Message unreadable to a reader that could read it, or replace Messages with one that does not name their ids?
- Observer: after B22's burst of 100 changes, every pushed digest is delivered or reachable from a delivered one through the ids merges name, and `message.get` opens each for its Door.

## P8 The user picks each Agent's Model (goal)

Every Agent roundup starts runs on the Model and Effort the user chose. For each Project the user sets a Model and an Effort for each Agent role roundup starts (the Door, a Subagent, and each role added later). The user can also set them for one Agent at its start, or while it runs. A Door picks a Subagent's Model from any the Adapter lists; an id it does not list is refused. A Model or Effort the user has not set is not passed, so the vendor's own default applies. A change to a running Agent applies at once, after one confirm that says the Agent re-reads its conversation on the new Model; the Agent then resumes the same conversation on it. The Adapter lists the Models and Efforts it offers; outside `crates/agents/<vendor>/` each is an opaque id (P4).

- Gate: does a path start or resume an Agent on a Model or Effort the user did not set and no Door's call picked from the Adapter's list; change a running Agent's Model or Effort without the confirm; or name a Model or Effort outside `crates/agents/<vendor>/`?
- Observer: for each Agent role, the Model and Effort the vendor program runs on (read from the program, since an environment variable outranks a flag) are the ones the user set, and the vendor's defaults when unset; a Door's `agent_spawn` with a Model off the list is refused; a confirmed change resumes the same conversation once, on the new Model.

## P9 roundup spends the user's usage only when asked

An Agent's turns use the user's configured login and gateway (P4), and its prompt cache saves most of what each turn costs. roundup starts an Agent only on the user's action or an Agent's tool call; an Agent may start, resume, message and steer any Agent (AP1 to AP4). It types a prompt into an Agent only to carry one of four things: the Agent's first prompt (H12); a Steer from the user or from any Agent (H11, AP3), never into a Terminal whose Agent waits on the user (AP6); a Message (B2), which reaches the Claude inbox and is not typed; or a Work order the user or that Agent set (O4). During one session it never changes what the vendor program caches: the Model, the Effort, the Brief's file, the settings file or the tool list `rup mcp` returns. The one exception is a change the user confirmed under P8, which resumes the Agent. It never types a vendor command into an Agent (for Claude Code: `/model`, `/effort`, `/compact`, `/clear`); `/model` would also overwrite the user's own default. Data that changes during a session, such as the Models a Door may pick (P8), reaches the Agent only in a tool result. Making hum a Todo's owner is the action that lets hum start and resume that Todo's Agents, on this Mac or CI, until the Todo leaves hum. A guest's call never starts, prompts or steers an Agent on your Mac; its one way in is a Message to the shared Workstream's Door (the Message case). A guest's Agents run on the guest's Mac under the guest's own login.

- Gate: does a path start an Agent without the user's action or an Agent's tool call; type a prompt that carries none of the four; change an Agent's Model, Effort, Brief's file, settings file or tool list during its session, other than a confirmed P8 change; type a vendor command into an Agent; or put data that changes during a session into the Brief's file or a tool's description? Does a guest method reach `Agents::prompt`, `agent.spawn` or a Terminal?
- Observer: `Agents::prompt` (H11) is the one function that types a prompt, and each of its callers passes one of the four; the Brief's file, the settings file and the `tools/list` reply of one session are the same bytes at its start and its end; `Agents::open` starts no program (A8).

## P10 The same work takes fewer turns (goal)

Messages pending for an Agent when it becomes `idle` are written to its inbox as one batch, so ten Messages cost one turn, not ten. The Brief's file (E1) is the same bytes for every Agent of one role, and what differs per Agent (its id, its Home, its peers) reaches it only in the Brief's start text (E3), so Agents started side by side in one folder can read one cache.

- Gate: does a path type a second prompt to an Agent where one prompt could carry both, or put per-Agent text into the Brief's file?
- Observer: with the fake `claude`, B22's burst types at most one prompt per `idle` of the Door; the Brief's files of two Doors are equal bytes; on the Mac, with `CLAUDE_CODE_ENABLE_TELEMETRY=1`, the second of two Doors started in one Project reads the cache on its first request (`claude_code.token.usage` of type `cacheRead` above zero, for the main conversation's Model).

## P11 Unfinished input (goal)

For every roundup-owned editable surface, routine navigation, Project/Agent switches, reload, incoming events, external edits and a rejected or failed submit preserve the exact unsubmitted work and its original Project, object and recipient. An external edit keeps the user draft and exposes the conflict; replacement of a question never authorizes delivery to the replacement. A failed older submit cannot overwrite a newer draft; the field shows the newest unsent text, and a draft no field can show is dropped from storage (#7978). A successful acknowledged submit consumes only its submitted revision; an explicit user discard consumes only the selected draft. A draft is never sent merely because it was restored. Declared credential fields retain their existing secret-handling policy rather than gaining automatic disk persistence. Live vendor Terminal input is never written by a Message (B3563c); roundup does not reconstruct a vendor editor after its process dies. A save/restore failure states what could not be retained while preserving the recoverable in-memory work.

- Gate: does the changed path lose or alter unsubmitted work or its original Project/object/recipient; overwrite a newer draft with an older failure; consume a revision other than the acknowledged submission or selected discard; send on restore; add credential persistence; write a Message to a live Terminal or reconstruct a dead vendor editor; deliver to a replaced question; hide an external-edit conflict; or hide a retention failure or destroy recoverable memory? No surface lists or counts drafts.
- Observer: For each changed editable surface, run the unfinished-input probes in `scenarios/product-continuity.md`: compare exact text and identities, submitted call counts and recoverable revisions before and after each action. Use the existing App seam for navigation/reload and real Daemon/public MCP or CLI seams for delivery and identity refusal.

## P12 What they made (goal)

Every published user-facing deliverable has a stable Project-scoped record identifying its maker, Home, title and the exact file/object revision or external target it names. It remains discoverable when its maker stops or its Worktree is cleaned up. Opening or sending it uses that recorded identity and its existing access rules; a mutable current link is explicitly distinguished from a published revision. An unavailable target is shown as unavailable with its cause, never silently replaced with another file, newer contents or another Agent's work. Explicit user removal and access revocation remain effective. A Made record that points at a Pad lives no longer than its Pad. User-facing deliverables enter this contract when deliberately published through a declared output capability; Terminal streams, tool scratch files, every source edit and every Todo state do not automatically become deliverables. Existing Pads, links, files and PRs compose into one discovery surface rather than duplicate authoring/storage systems or a custom Agent conversation UI.

- Gate: does a declared publication lack stable Project/maker/Home/title/target identity; disappear with its maker or Worktree; open/send a substituted target or revision; conflate a mutable current link with a published revision; hide unavailability or its cause; override removal, revocation or a user Home move; publish undeclared scratch work; or duplicate an existing authoring/storage system or introduce a custom Agent conversation UI?
- Observer: Publish distinct same-titled targets in two Projects, stop their makers and remove source Worktrees, then discover/open/send by recorded identity. Apply the deliverable probes in `scenarios/product-continuity.md`, checking exact revision or explicit unavailability, permissions, user moves/removal and no publication from scratch files.

## P14 roundup computes and shows no cost, price or token counts

The Time and Timeline views and measurement machinery are removed (`scenarios/remove-time-timeline.md`, U4454a–d). roundup reads, sums, prices, stores, sends and shows no token count, money amount, rate, price estimate or plan-limit percentage; Claude Code's own `/cost` and `/usage` already cover them. One exception, by the owner's choice (2026-12-12, "As she drew it, tokens too"): the Session chart Mode shows each Claude Code session's token total, as dot area and in the chart's own labels (size key, month totals, largest session), and rupd reads and keeps that total per session for it. A second internal exception serves the `auto` Engine router (`scenarios/auto-route.md`, AR1–AR4): rupd may hold an Adapter's quota headroom and a cost-tier weight to pick an Engine, Model and Effort, and never sends or shows either, nor a money amount or token count (AR4). Cost, price, rate, plan-limit percentage and a usage meter stay barred on every surface, and so do tokens on every other surface. This is a non-goal, not a backlog: an Issue that asks for cost, price, a usage meter or tokens anywhere but the Session chart is answered with this principle and is not built.

- Gate: does a path parse a vendor record's usage or money, hold a rate or price, store or send a token or money value, or show one in the App, a Card, the CLI or a tool reply, other than a session's token total that the Session chart's record keeps and its chart draws as dot area and labels?
- Observer: `u3016l_no_cost_or_token_names_remain` finds no cost, price, rate or plan-limit name in the App, crates or contracts, and a token name only in the session record, the chart element and the Session chart Extension, each named in the test, and `u3016l_vendor_usage_and_cost_fields_are_dropped_at_the_adapter` reads a fixture that carries usage and cost and gets time and the session's token total, no cost, and no token on a Card, the CLI or a tool reply.

## P15 One open protocol per layer below roundup

roundup owns attention and coordination: which matter sits in the centre, who may ask the user, and the records Agents coordinate through (Doors, Messages, Todos, Pads). Everything below it (machines, terminal hosts, transport, the Agent program) it drives through one open protocol per layer and re-implements none. A layer qualifies only if it is open source, reached through the user's own ssh (except Tailcat, below), and passes the Agent's status (OSC 7501) and roundup's channel (hooks, MCP) through unchanged (`docs/adr/0012-herdr-core-machine-layer.md`). GitHub Actions is one layer roundup reaches through GitHub instead of ssh: a CI Agent runs roundup's own rupd on the runner, its reports and Terminal bytes travel through the repo's git refs, and roundup reads them through your `gh`. Only hum starts Agents there yet. Tailcat is the one other layer, between a shared Workstream's owner and guests: open source, WireGuard keys held only on the two Macs, relays that see only encrypted bytes, no relay or account server run by roundup, and identity from GitHub's public key list.

- Gate: does code re-implement a layer below roundup (machine, terminal host, transport, Agent program) that an open protocol serves, or does a layer sit under roundup that is closed source, needs more than the user's own ssh, or alters OSC 7501, hooks or MCP?
- Observer: MC1 (`machine.list` is read as it is and roundup stores no machine row) and the Spike's OSC 7501 and hook pass-through (`spikes/herdr-core-client/REPORT.md`, PR #6705).

## P16 The centre and the way to the next matter

Everything the user sees is the matter in the centre or the way to choose the next one. A machine shows only as a chip or a status on an Agent. Signals from below reach the user only through the Door and the alerts the user turned on (P3). A guest's Agent shows as a row with a chip naming its Mac; a guest is never a Rail level. Every prompt and edit names its sender by GitHub login, the owner included. roundup's own window already passes: the shelf follows the Rail's selection. Customisation changes how a matter looks and what acts on it, never this Principle. An Extension's panel is the centre of its own Mode on the Rail, never beside the centre: it shows when you select that Mode, and raises no alert, Toast, badge or count.

- Gate: does a machine show anywhere but as a chip or a status on an Agent (a sidebar, a Rail level, a dispatch panel), or does a signal from below reach the user other than through the Door and the alerts the user turned on?
- Observer: MC3 (no surface but the Agent's chip or status shows a machine) and MC4 (a missing machine layer raises no alert).


## P17 Cost follows change, and the user waits on nothing

Slowness comes from cost that grows with history, Agent count or time, and from copies nobody refreshes on a change. Six rules, each with a Gate and an Observer that are machine checks (`scenarios/perf-principle.md`). Terms: "plain terminal" is a plain PTY running `cat` on the same Mac, measured with `~/.claude/scripts/echo-probe/probe.py N pty` against `probe.py N daemon`; "web view memory" is `footprint <pid>` of the App's WebKit content process; "idle CPU" is process CPU-time deltas over 30 minutes for every roundup process and the children it starts, never `ps` %CPU or `rup busy` alone.

1. **Cost follows change.** CPU, allocations, wakeups and bytes held grow with what changed or what the user asked to see, never with history, store size, Agent count or time passing. Search and export span the store by nature; they meet their response budget at 100×.
   - Gate P17.G1: does a changed path do work that grows with rows, Agents, worktrees or elapsed time when the change is the same size, or start a timer or child process that fires while nothing changes?
   - Observer P17.O1: a fixture at 1× and 100× (rows, Agents, worktrees) with the same change does work within 10%; with nothing changing for 60 s, no roundup timer fires and no child process starts.
2. **A cache is never the first fix.** A cache is a stored value derived from data roundup owns that some write leaves unchanged until a reader, a timer or a miss refreshes it. A compiled constant and a value its writer updates in the same step (an index, a count, a reactive memo) are not caches. A slow read is redesigned first (P17.4). An existing cache stays only while its measured with and without pair beats every redesign tried against it (`docs/perf.md`, "Layout rewrites: audit cases").
   - Gate P17.G2: does any write to the source finish without updating this value in the same step, with no with and without table in `docs/perf.md` or the PR that beats every redesign tried? Yes → delete it and make the read fast.
   - Observer P17.O2: write to the source, then read the value with no timer, miss or second read between them; it equals a fresh read of the source. A cache that fails this keeps its place only through its with and without table.
3. **Outside state folds on its change.** A copy of state roundup does not own (git, GitHub, Claude Code transcripts) updates only on that source's change signal; where none exists, only while something is pending (a running check, armed auto-merge) or right after roundup's own act (a push, an Agent's `gh` command). It shows its age.
   - Gate P17.G3: is a copy of outside state refreshed by a timer or by a read, or does it show no age?
   - Observer P17.O3: with nothing pending and no act of roundup's own, a copy's source is read zero times in 60 s; a change signal or an act refreshes it once.
4. **Data in the layout its hottest reader walks.** A hot path is Rust code that runs per keystroke, per output chunk, per event or per tick in `crates/agents`, `crates/terminal`, the Daemon (`crates/rupd`) or the GPUI terminal. Cold paths (once per user action, per RPC write, at startup, or at most 1 Hz), UI copy and the web App are outside. On a hot path each shape on the right gives way to the one on the left:

   | Use | Instead of | Applies when |
   |---|---|---|
   | flat array indexed by a dense integer handle | `HashMap`/`BTreeMap` keyed by that integer | the keys are dense and the path looks up or walks them |
   | an index into that array as the link | `Rc`, `Arc`, `Box` or a reference between items | the items live in one array |
   | tag bits in the handle's upper bits | a side table read each step for the tag | the tag is fixed for the handle's life |
   | one array per field (structure of arrays) | an array of records | a loop reads one field of many records |
   | inline capacity (`smallvec` or `arrayvec`) | a heap `Vec` | the path allocates the list on every operation and it usually holds under the capacity |
   | a bitset | `Vec<bool>` | the flags are read or counted as a set |

   A cache is never the first fix: redesign first (P17.2). A rewrite lands only with its measured pair; one that measures no faster than the shape it replaces is dropped (`docs/perf.md`, "Layout rewrites: audit cases").
   - Gate P17.G4: does a PR that adds or changes a hot-path structure carry no before and after table of allocations and time per operation, or does the table show no gain, or does the PR leave a changed hot-path structure in a shape from the Instead-of column with no table showing why it stays?
   - Observer P17.O4: the PR's before and after table of allocations and time per operation, from one observer command on one host (`docs/perf.md`, R25–R27).
5. **The user waits on nothing roundup holds.** Typing echo p95 is at most 2 ms above a plain terminal on the same Mac, ten Agents working. A local action (select a Rail row, switch Terminal, open a Pad, Todo or Changes) paints its final layout in the next frame (16 ms p95) with no Loading frame; model, git and GitHub content arrives in place at final size.
   - Gate P17.G5: does a local action show a Loading frame, or paint a layout that changes size when content arrives, or does a path add to typing echo?
   - Observer P17.O5: `probe.py N daemon` p95 minus `probe.py N pty` p95 is at most 2 ms with ten Agents working; `just perf-keystroke` switch and open runs paint the final layout within 16 ms p95 with zero Loading frames.
6. **Idle costs nothing; memory follows the screen.** Ten idle Agents in three Projects: all roundup processes under 1% of a core over 30 min, children counted. Web view memory is at most 400 MB with 10 Agents and 10 Terminals opened once. Daemon threads stay flat as Agents grow.
   - Gate P17.G6: does a changed path add idle CPU, a web view allocation kept after its screen closes, or a thread per Agent?
   - Observer P17.O6: idle CPU deltas under 1% of a core over 30 min with children counted; `footprint` of the WebKit content process at most 400 MB; Daemon thread count equal at 1 and 10 Agents.

A performance PR carries a Gate answer for the rules its type names; the Reviewer rejects a missing one.

| PR type | Rules shown |
|---|---|
| Daemon read | 1, 2, 3 |
| Daemon timer | 1, 3, 6 |
| Terminal path | 4, 5 |
| App list | 1, 4, 5 |
| App start | 5, 6 |

Copies of outside state stay, refreshed only on a change signal; a cache of roundup's own data goes unless its measured with and without pair beats every redesign tried (the user's picks, 2026-12-07 and 2026-12-20).
