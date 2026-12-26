# Why the Agents crate orders, bounds and guards as it does

Status: Accepted

## Decision

Each line is a choice in `crates/agents` that the code cannot explain by itself.

### Adoption

- `agent.adopt` and `agent.adoptable` are no Agent tool: only the user's pick names the worktree an Agent is adopted into, never an Agent.
- A failed `agent.adopt` removes the Rail node only and never touches git's side, because the worktree is the user's.

### Run and Slot

- A `Run` can be closing and exited at once, since a stop may be under way after the program has gone.
- Signals that reach `agent.signal` while a launch is `Starting` or `Resuming` are parked and applied in arrival order once the Agent is registered.
- Promotion and timeout each claim a Resume's `done` sender under the `runs` lock; a failed Resume sends only after cleanup, so a timer that loses the claim still awaits the sender.
- A Resume keeps the stashed Run until the launch is acknowledged, and `ResumeCleanup` keeps it until cleanup is confirmed or the user stops it, so a rollback can restore it.
- Status is published while the caller holds `runs`, so announcements leave in the order the Status changed; `emit` never blocks.
- An Interrupt's Esc leaves no Stop hook, so the turn it ends is read from the Terminal title that follows.
- The first named cause of a Run's end stands, and an exit nobody here caused and Claude Code did not report is the host's signal.
- A repeated `SessionStart` keeps the first instant, so it cannot extend the wait for a new Ask's Terminal to be ready.
- A ready title that arrives before a Resume's ack is retained, so the reserved first prompt can still enter.
- The first prompt of a Resume is reserved before the acknowledging Status can admit Messages.
- A first Steer's result may be settled for an active effect only by its physical writer, and it is retained after the ack so a dropped coordinator can retry.
- A first prompt whose bound lapsed with no Signal is no longer awaited, yet one not yet typed still goes at a late `SessionStart`, and the `idle` the lapse settles to is no report that the Terminal shows its idle prompt.
- A new Ask's first Steer is sent byte for byte, while other starts add the startup Context.
- `Runs` parses the node id once per call, and a Slot write keeps the Agent's facts, which only a remove forgets.
- The Channel fact of an earlier Attempt reads as `pending`.
- A Resume keeps the input the conversation already received as admitted, and a retained Order alone is not input.

### Claude Code Status

- `STAR_HOLD` is 200 ms: across 9 dialogs the star came 18 to 79 ms before its `PermissionRequest`. Shorter flickers `idle` before a dialog; longer delays the `idle` of an Esc during an auto-allowed tool.
- `SPINNER_HOLD` is 3000 ms, about three times the largest gap between ◐/◑ titles (0.99 s in `spikes/hooks-state/screen*.jsonl`), since Claude Code can draw one spinner after `Stop` with no star after it.
- `STALL_MS` is 10 minutes: Claude Code redraws its spinner about once a second, so that long a silence means the program sits at its prompt or is hung, and a typed Message is still taken or queued.
- Claude Code exits on three Ctrl+C presses, which end it from idle, a draft or mid-turn (observed on 2.1.302); two `^C` in one write do not end a turn, so each press waits `EXIT_PRESS_GAP`. A fullscreen session ended another way within 10 s counts as a failed start, and two turn fullscreen off for the whole machine.
- `MARKERS` are kept from every program the Daemon starts, since a Daemon run inside Claude Code would pass them on and the program would believe itself nested.
- A spinner never ends `needs-you`, because a denied dialog resumes it with no hook, and a star means `idle` only for a `working` Agent.
- A title never ends a turn a Message started, since no prompt Signal opened it; only the one star an Esc leaves does, and an Esc on a star already shown is read at the next Tick.
- A compaction shows a star and restarts the vendor's session inside the turn, so neither ends it, and only the completed-compaction event counts as a compaction.
- A `Stop` of another turn, a `SessionEnd` with reason `other` and a replayed `Stop` are no evidence the current turn ended, and a tool call after a `Stop` shows the turn still runs.
- A Clarification order's Steer is no one's ask, so it never names the Agent.

### agy

- agy's hook and launch facts were recorded from real sessions of agy 1.5.25 to 1.5.27 (2026-12).
- A `Stop` with background tasks still running leaves the work going, and a late `PreInvocation` draining from the Spool while an OSC 7501 prompt holds `needs-you` leaves it open until agy reports `state=working`.
- agy reports permission, `ask_question` and sign-in prompts as OSC 7501 `state=blocked`, cleared by `state=working` (answered) or `state=idle` or `state=done` (cancelled), so any `state=blocked` opens `needs-you`, unknown or missing `kind` included.
- agy's startup credential loading flashes `state=blocked:kind=auth` for about 15 to 50 ms, so it is deferred by `STARTUP_AUTH_DEFER_MS` only before the first turn; a repeated report keeps the first deadline.
- agy reads hooks, MCP servers and standing rules only from a customization root and takes no launch flag for them, so a launch writes them into a folder of roundup's own added with `--add-dir`, never into the user's project or `~/.gemini`.
- agy runs an Agent in the first of its workspace folders in sorted order, so a launch refuses a cwd that the launch folder does not sort after.
- agy's prompt is passed as `--prompt-interactive=<prompt>` so a prompt starting with a dash is not read as a flag.
- agy reads a hook's stdout as JSON and a failing `rup signal` must not fail the turn, so the hook answers `{}`.
- agy's OSC 7501 variable `AGY_CLI_OSC7501` enables status reports without its startup probe and is left alone when the user already set it.
- agy's `config.json` `plugins.<dir>.enabled` overrides a manifest's `disabled` flag, and an absent entry means enabled.
- `agy models` prints `<id><TAB><label>` lines with banners such as `Fetching…`, and the Models list is read in the background so no caller waits on the vendor.

### Codex

- Codex's hook payloads carry `turn_id` where Claude Code's carry `prompt_id`, which tells them apart (facts recorded from codex-cli 0.174.0).
- A Codex Signal is used for naming only; its Kind comes from the Terminal's program status.

- A launch passes no flag beyond `--cd` and `-c` overrides, since a Codex release may lack another (CA6). The `--` before the prompt keeps a prompt that starts with a dash from reading as a flag.
- The user's login stays in Codex's own home: nothing is set or copied there, and the only reads there are whether a moo plugin is installed and the configured Model (CA7).
- The Brief goes in `developer_instructions`, which adds to Codex's base instructions; `model_instructions_file` would replace them (CA2).
- Codex starts an MCP server with a filtered environment, so `rup mcp` is handed this Daemon's socket, else it would dial the default one.
- Codex keeps the trust of a hook a `-c` override defines in its `session_flags` layer, keyed by event, group and handler. The trusted hash in the tests is what codex-cli 0.177.3 `hooks/list` gave.
- Of the pinned moo.md plugins only hope, hunch and hold carry Codex hooks. Codex lists a skill itself only from its own home, so the model reads theirs by path (CA9).
- A launch refuses a symlinked agents or launch folder before writing anything (A13), and clears an earlier launch's unpacked tree so it holds exactly this selection.

### Asks

- Ask intake is durable and its Steers are user-authorized, kept apart from Message delivery.
- A routed part may stay `queued` for a Door that never idles, so `QUEUED_BOUND` (5 minutes) ends the wait.
- Each Door has one delivery worker, and Placement call results are serialized in send order.
- The delivery worker registers for `observed` before prompt's admission, including a no-write BUSY, so a `notify_waiters` cannot be lost.
- The delivery worker takes the `doors` lock in the same order as wake and finish, so a concurrent enqueue cannot lose its wake.
- A queued part of a removed Workstream reports its cause only after the Rail deletion settles, and a closing Attempt never grants input admission.
- A part is claimed in the store before its effect (creating a Workstream or typing), so a crash may lose the effect but never duplicate it; BUSY guarantees no bytes were written and is the only retry.
- Bytes written with no receipt leave a part `typed`; only a part with nothing written fails.
- A Placement answer for a part the owner dropped meanwhile is ignored, and a store write replaces parts only if none was dropped since they were read.
- A killed Placement is never called again, and a typed claim made before the write stays final after a restart.
- A second next-Ask guess asked while one runs shares its answer, and a failed or empty call answers `None` quietly.
- Workstream names may contain spaces, so the longest supplied name before its separator is matched.
- An Ask `#` or `@` token starts at the start of the text or after a space and takes the longest known name ending at a space or the end.

### Brief

- The Brief holds only what is the same for every Agent of a role and names no vendor's tool, so sessions share one prompt cache; names, Terminal ids, parents, peers and Todos change and reach the Agent in its start Context.
- The Brief carries no tool description, since the MCP server sends each one when the tool loads, and it describes a tool only once `crates/rup` offers it.
- `assets/reduce.md` is `hope/skills/reduce/SKILL.md` of `saadshahd/moo.md` at commit 595eda0e3b477d1af1daad82f395073d4f912c8d, vendored byte for byte.
- The Brief asks for commands in fenced `sh` blocks because the Daemon reads a command from that label.
- The clash question's order lives in the `agent_check_report` description, read before the call, not in the Brief.
- A scout takes the Subagent's Model and Effort, so it is no entry of `Role::ALL`.

### Door and Modes

- A Mode prompt is typed only into the matching fresh, idle Mode Agent, and it is never retried because the coordinator persists its typing fence before calling.
- A failed Mode restart is retryable only when no launched program remains; a launch can cross the program boundary before its Rail attachment fails, so only a Terminal snapshot rules out an orphan, and unconfirmed cleanup returns `UNKNOWN_OUTCOME`.
- A saved conversation belongs to its Engine, so a resume naming another Engine is refused rather than restarted fresh.
- A saved conversation that cannot resume fails and never starts a fresh Door.
- A program the Terminal core lists live for a node is its run, so none starts beside it.
- A spawned Mode is told by its saved prompt, so no role is stored for it.

### Events and names

- A parked Signal whose `rail.rename` write fails must not panic, because a panic would poison the `rail` and `runs` locks.
- A parked `SessionStart` whose conversation save fails aborts the drain and puts the Agent back as `Running`, so the caller's failed-spawn cleanup still finds its Attempt.
- A title or Tick never reaches a `Starting` id in production, and if it does it answers not found like any unknown id.
- The fold decides without reading the clock or taking a lock, and lists its effects in the order they run, stopping at the first failure; background work and finish counts are saved before the Status is published.
- No title star gates coordination, which waits for `SessionStart`.
- A waiting prompt that no writer owns is refused, while a released or queued writer publishes its own completion.
- An Observation from an earlier Attempt is ignored and never an error to its sender.
- Only an Agent this Daemon accepted starts a transcript watch, receipt scan or link read, so a Signal for another id leaves no thread behind.
- A hooked Claude Code ignores its Terminal's program status and keeps only its Signals.
- A Channel that is `up` stays up for its Attempt, and `missing` never replaces it.
- A conversation is saved before its Signal applies; a failed save fails the call, settles `error` and stops the Terminal, since `agent.spawn` has already returned.
- Registration applies parked Signals in one `rail`-then-`runs` lock section, so no later Signal overtakes them or finds the Agent missing; a rename and a prompt take the locks in that order too.
- Only the matching ack of a Resume releases the first prompt; in a Fork that ack is a `SessionStart` with source `fork` and a new conversation id, which becomes the saved one.
- A `Starting` Slot holds a bounded number of parked Signals and drops the oldest, logged.
- A submission that arrives after its Steer timed out is still acknowledged, so a coordinator retry need not Resume again.
- A Status that fails to save is still announced, since only a reopen loses it.
- Tool calls are announced under the `runs` lock, and an automatic rename publishes under the Rail lock, so both keep order with what else is announced.
- Project teardown wakes `observed` waiters, since the receiver's shutdown holds only that notification.
- The Terminal watcher may lag and lose old events but never the exit, which is sent last; a Tick shares the process snapshot, while a Title or Exit needs a fresh one.

### File stream

- A file watch or unwatch waits on the watcher's event thread, so that thread only queues and routing runs on another thread; backend calls are planned under the table lock and applied in order after it.
- A folder made between finding a waiting root's nearest parent and arming that watch raises no event, so after arming the parent is found again until stable and the owners rescan.
- A root that does not exist is watched through its nearest parent, and its owners read it once when it appears.
- Events name real paths and a temp folder is a link on macOS, so paths are resolved before matching.
- The `notify` crate reports no event ids, so its backend always starts from now.

### First prompt

- A first prompt with no receipt within `FIRST_PROMPT_BOUND` turns from `prepared` to `uncertain`; the bound counts from the delivery's saved start time, and a Daemon reopen re-arms it because it drops the timers.
- The bound reads the Daemon's clock every `BOUND_READ`, so a clock that jumps ahead (a sleeping Mac) ends it without waiting out the timer.
- An idle Claude Code takes no turn from an inbox note, so the first prompt is typed once when a started session sends no Signal within the grace; each title restarts the grace, since a loading child reads the note late.
- A delivered Message is the next prompt and the vendor fires no prompt Signal for it, and Claude Code may take inbox entries before they are marked in flight, so the transcript is scanned again.

### GitHub state

- The GitHub state of a kept Worktree's branch is asked only when the worker says so, with the last ETag (a `304` keeps the folded body, a `404` is no body), never by a read.
- A repository with no remote starts no `gh`, and a failed ask keeps the folded pull request as behind.

### Memory guard

- A process is an Agent's when its environment holds `ROUNDUP_AGENT` and one of this Daemon's `RUPD_SOCKET`s, or its Project data folder with a dead socket; a marker with another Daemon's socket is that Daemon's.
- The Daemon and its descendants are never an Agent's process, since a Daemon an Agent started inherits that Agent's marker.
- The guard only ever ends processes and never stops them, since a stopped process keeps its memory, and it neither resumes nor reruns anything.
- The guard never ends a `claude` program, which it matches by the launched path because Claude Code runs as `versions/<version>`.
- macOS shows no environment for its own programs such as `/bin/sh`, so a hidden parent (or hidden grandparent chain ending at init or that Agent) of an Agent's process is that Agent's.
- A process an Agent left that re-parents to init before any reading saw it is found by reading init's children after the Agent ends.
- A marked pid stays a root, so it remains the Agent's after its parent exits.
- `start` with `pid` names a process even after the pid is reused.
- A leftover helper is a `dns-sd` or a Chrome for Testing with parent pid 1 older than `HELPER_AGE_SECS`, a younger one may still be starting. A `herdr-core` server is never one: launchd starts it, so its parent is pid 1 while it serves every Terminal of its session.
- An ended Agent is one not in `live` with no `protected` process, because while its own program runs every process it started is its.
- The live set is read after the process readings.
- `kern.memorystatus_vm_pressure_level` reads 1 normal, 2 warning, 4 critical, and Linux reads 1.
- macOS memory is `phys_footprint`, the figure Activity Monitor shows; elsewhere the RSS from `/proc` stands.
- The guard locks its memory so the sampler runs while the Mac thrashes; macOS has no `mlockall` and a refusal is harmless.
- The guard tells its listener before the kill's exit is seen, so the run names the guard as the cause.
- The sampler parks with no timer while no Agent has a program, and a wake that lands before the wait is kept.
- The guard reads on change notices plus a repair timer, not a tick: Linux gives no notice for a process starting or ending in a tree, and on macOS `NOTE_TRACK` does not follow a fork, so each new child is watched on the fork notice.

### Handoff, jobs and import

- A Mode stays on handoff, so its builder starts as its own root Agent.
- A handed-off Agent ends only after its builder runs and it has its reply, and a picked-up Agent is retired only once the new Agent runs.
- A pickup note written from a saved conversation marks every decision `working`, because the model cannot know what the owner decided.
- Idle Job ending counts from the later of the Status change and the user's last input, and a screen the Daemon cannot read counts as unsent input, since ending the session would lose it.
- A Job stop fact's id names the Job and its Attempt, so offering it again offers the same fact.
- Reading open Jobs starts nothing, and a question or an earlier Attempt's report does not close a Job.
- An import selection over `MAX_SELECTIONS` is refused, never silently dropped, and listing conversations is read-only.
- A launch can fail after an import is published, so the retained Agent is exposed for Resume.
- Continue here removes the placed conversation file because the Adapter keeps one saved identity per session and the import is the copy that stays.

### Ids and clocks

- `AgentId::parse` accepts only a positive decimal with no sign or leading zero, so `"01"` is not Agent 1 and a `;` or `../` never reaches a shell word or a path; it allocates nothing because the Rail parses one per node.
- A conversation id is accepted only as a plain `8-4-4-4-12` hex UUID, with no braces or `urn:uuid:` form.
- A folded GitHub state's `read_at` is seconds since the Unix epoch, and `Agents::now` is milliseconds on the injected clock.

### Launch files

- A launch file is written to a fresh temp file and renamed over its path, so no reader sees half a file, two writers never share a temp file, and a symlink planted in the Project is replaced or removed, never followed.
- A rewritten launch file keeps its old permissions because the config holds credentials.
- The OpenCode launch refuses a symlinked agents or plugin folder before writing anything, since a write through it could land anywhere.
- OpenCode's config is passed in `OPENCODE_CONFIG_CONTENT`, which the vendor merges over the user's config instead of replacing it.

### OpenCode

- OpenCode payload facts come from real runs of opencode 1.16.2 (2026-12-09) and 2.5.1 (2026-12-13).
- OpenCode 2.x uses a shared service that ignores `OPENCODE_CONFIG_CONTENT`, and 1.x rejects `--standalone` and `--auto`, so those flags depend on the major version.
- The naming plugin serves both majors (1.x runs the named export's `chat.message` hook, 2.x only the default export's `prompt` hook), and sends each prompt text once because 2.x may repeat it.
- On 2.x the shared service ignores the launch's `model` once it has run any session and the TUI re-asserts its own selection, so the plugin pins the model at each prompt admission and again as it resolves.
- moo's OpenCode plugin reads every plugin folder and `package.json` beside `opencode/` and has no dependency to install.
- The agents socket path is in the launch environment because the guard marks an Agent's processes by its Daemon's socket.

### Models, links and model calls

- Listing a vendor's Models never blocks the caller: one background read, bounded and killed and reaped past its bound, with the built-in list until it succeeds.
- Turn links are read by one model call off every lock; a failed or unparsable answer keeps the last set, the cause is logged without any turn text, and the read cursor is saved so a restart reads only past it.
- The stop judge allows the model 20 s because the real call takes 5.5 to 10 s wall on the owner's Mac.
- The stop rules read only the closing paragraph (plus the one above a closing list) within a byte bound, so a replayed Stop of a long message costs no more than a short one.
- The stop weights are a linear score over hashed words, not an embedding or a network: it decides in under a millisecond with two crates already locked, and the file of numbers cannot be read back as text.
- The stop weights and the stop rules share two bars with the provider's answer (0.8 and 0.2), so one meaning of unsure holds for all of them.
- A sentence where a negator precedes an asking phrase denies the ask, and waiting on the Agent's own work (checks, builds, shells) asks the user nothing.
- A Stop that asked in text leaves the Agent at its prompt, unlike a native question's dialog, so a Message can be written to it and answers it.
- A repeated log cause rewrites the last line with a count and the latest time, and an empty cause is no failure.
- The links header preference is stored as "off", so a Daemon that was never told shows it.
- Model, Effort and Engine ids are opaque outside their Adapter, and an Engine no Adapter offers is refused, never launched as another.
- A Role's Project default applies only when its Engine is the start's Engine.
- The launch Engine check reads the call's own parameter, never an Engine roundup filled in.
- An Agent cannot select broader launch permissions on the user's behalf, and only the user or the program sends start settings.
- A Builder on its default Model whose PR checks failed moves to Opus, once.

### Placement

- Placement answers are untrusted until checked against the request; a repeated substring is placed by backtracking with a bounded budget, so ambiguous model output turns unclear instead of blocking the Daemon.
- A Placement implementation kills and reaps its process before returning a timeout.

### Status folds and resume

- Every `needs-you` Status carries a question the user can read, or the Status stays.
- A hooked Adapter launched with an opening prompt starts `working` but counts as not yet worked, so a vendor's startup auth flash stays suppressed until the first real turn signal.
- After a Claude service error roundup resumes three times (1, 4 and 16 min, full jitter); a resume never fires while its turn runs, and a turn or Message nobody scheduled cancels the rest.
- A resume wait with no due time is exhausted: its third resume was sent.
- A resume timeout first applies a start signal still parked or in the Spool, and otherwise names what the new run was doing.
- An Agent whose program ended before its first prompt has no Claude Code transcript, so resume starts it fresh.
- A failed or empty `/` command ask still marks the session asked, so it is not asked again.
- A prompt to a `starting` session waits in its inbox and is never refused as Working.
- A first-prompt delivery is retried only when the inbox write itself fails, and its count is saved so a reopen continues it.
- The late permission Notification, the spurious `SubagentStop` and display noise say nothing about an Agent, and an unknown hook event logs its name only, since the payload carries prompts and tool input.
- A blocking dialog ends only with its own answer, an Esc, a stop or a session boundary.
- A REPL script's `AskUserQuestion` returns at once with no answer while its dialog still waits; the answer arrives as that call's answered `PostToolUse` or the REPL's `UserPromptSubmit`.
- Answers are read from the whole `tool_response` or from the mark the cut line keeps in its place.

### Processes and terminals

- A caller's Agent is decided from its process ancestry, never from what it claims.
- Parent lookups read the kernel directly, because a spawned process per ancestor costs a frame on every Terminal write, and are skipped when no `claude` runs.
- One cached `ps` read serves every reader in a poll interval: the lock is held across the read so concurrent readers share it, and a failed read drops the old snapshot.
- A `comm` holding a space spills into `args` in the `ppid comm args` view, as `ps` itself printed it.
- A command group is killed on drop (timeout, cancel, exit, or a dropped Agent), so hook descendants never outlive their phase.
- A printed command runs only if the Agent printed it, and claiming and choosing its shell are one step, so two quick clicks never share a busy shell.
- Rewind goes only through a provider's documented call: Codex `thread/rollback` needs its app-server and restores no files, and pi documents none.

### Rail store

- Importing a closed conversation reserves source and nodes in one transaction, hidden until one publish transaction, so no interruption exposes an untracked node or loses an identity.
- A removed Agent's record keeps its vendor conversation marked as represented.
- A Rail removal and its Todo, Pad, Touch and file staging share one transaction, and nothing is published before it commits.
- On restore, a surviving row's newer values and newer user moves win over the retained removal.
- An explicit move or grouping supersedes a node's retained undo placement.
- A spare or prepared directory is reserved durably in one statement before git touches it, so two starts never both win.
- An unreadable stored Order or CI link reads as none.
- A node or Project with no Machine is on this Mac.
- Stored `mode_prompt` stays in the `opening_prompt` column because Project migrations only add.
- The Rail tree read is held to instruction and allocation budgets: test the closure gate once, keep finish counts beside nodes, reserve from the previous length and reuse the payload buffer.
- A new Agent and its starting mark are one insert, so a failed write leaves no node.

### Worktree state and git

- Git reads for a tool-call Signal happen while neither `runs` nor `rail` is locked, so a slow repository never stalls a Terminal write.
- A listing read for a Signal that is then dropped (old Attempt, stopping Agent) still owns its files to the Agent.
- A local Worktree read is discarded if the Worktree's identity changed while it ran.
- GitHub asks run beside the fold worker, so a slow `gh` never delays a git change.
- A recursive watch on Linux arms a new folder only after it exists, so a push may report only the folder, which is read after changes settle.
- A change signal, not the tool-call marker, forces a fresh Worktree read.
- Tests of the watched Worktree wait in real time, because a paused clock cannot see the OS watcher thread run.

### PR checks

- `gh` exits 1 with no answer when no remote points at a GitHub host.
- A required check that no run or status reports yet is pending, never passing, and only evidence bound to the current head is current.

### Spare and prepared Worktrees

- A Spare Worktree's ready file exists only while it is idle and every command succeeded, so a folder without one was cut short; a taker claims it first, so spawn, refresh and fill never share one.
- A Spare folder an Agent holds is never counted as free, whatever its `HEAD` reads.
- Project git reads for spares run off the async threads and are cut off, so a hung git never holds Daemon shutdown.
- Remote refs are refreshed on change signals (Project open, turn-on, spawn, push), never on a timer, and an unanswered remote leaves the refs as they were.
- A prepared directory is enrolled only by explicit configuration and stays enrolled while an Agent uses it; if parking it on undo is refused, the reservation stays.
- Extra folders a spawn names must resolve, symlinks included, under the temporary folder or the caller's home, with no `..`.

### Spots

- Posted Spots live in memory only; a restart drops them and a tool's next post brings them back.

### Claude Code transcripts and conversation copies

- An injected fault in an import is thread-local, so it never reaches another test's import, and it leaves no partial file to mask the next one.
- A new directory gets its own fsync, else a crash can lose it.
- Claude Code writes no transcript before the first prompt, so with no sidecar a conversation counts as saved.
- Claude Code may be mid-append, so an import freezes, and a read parses, only complete records.
- Only a synced file takes the transcript name, and the hard link stays until the Rail commits.
- Discarding a copy removes only the same inode with the exact bytes, or a prefix of the reserved text after an interrupted write, so a user's edit is never lost. Finishing a copy releases only the proof link and may be repeated after a crash.
- The card pattern mirrors `CARD_RE` of moo.md `hunch/hooks/tend.tsx`, and context part names are those Claude Code 2.1.296 lists in `/context`.
- A lost transcript snapshot only costs a whole read after restart. A refresh of one must hold no lock another call waits on.
- A printed block is read from the conversation record, because the screen drops code fences. Resolved paths are cached, because resolving one starts the SDK's sidecar, which is also why a failed lookup waits before it retries.

### Claude Code launch, signals and listings

- A background process is told from a reused PID by its start time. Its command is read out of the `<shell> -c source …/shell-snapshots/… && eval '<command>' …` form, less a leading `cd <dir>;` or `cd <dir> &&`.
- `rup signal` spools only what a Daemon reads, cut as its reader cuts it, to bound a Spool line. Answers are marked before `tool_response` is cut to a preview, and the preview of a preview is itself.
- An inbox peer compares the whole note, so it carries no transport id. Only a running process counts as a session, because a killed one leaves its files. Receipts are read in transcript order, not Message id order.
- Receipt parsing keeps only receipt-sized strings in Serde's buffer (256 encoded bytes hold a fully escaped UUID) and recurses through Serde, because `IgnoredAny` skips its depth limit.
- Trust of a folder is one at a time, so two threads never break each other's stale config lock. It is keyed by the NFC path Claude Code looks up, never overwrites an unreadable config, is never withdrawn, and never names the home folder, which would trust every non-git folder below it.
- `rup` is launched by absolute path, because a hook's `PATH` is not trusted.
- Launch settings hold only roundup's keys, since Claude Code loads the user's sources itself. Inbound messages are accepted because Claude Code's inbox classes differ from the note's mode label and the Route and actor are already checked. Directories the settings name are not asked about, which would hold the first prompt.
- The background-exit handoff is off, else Claude Code hands the session to its background service when its client exits. The renderer is set so failed starts do not take fullscreen from a user who picked none. Code Mode is named where tool options leave it out, else Claude Code warns at every start.
- `RUPD_SOCKET` is left out of the MCP config, because the server inherits it from Claude Code, and the naming guide is fixed at launch because the server never rereads it. The guard marks an Agent's processes by that socket, set or default.
- Model and effort overrides are variables that beat the user's own settings and `--effort`. The launcher must live while its Agents run, since it owns their plugin bundle.
- A symlinked agents directory could land a launch write anywhere. A symlinked settings file is followed, so a dotfiles manager's link stays a link.
- The config lock's stale age is the `proper-lockfile` default (a live holder refreshes every 5 s), and its future mtimes are not stale. Claude Code refuses a messaging socket in a folder others can reach. Settings merge as Claude Code merges them: null is a value, lists concatenate and roundup's own values win.
- The plugin probe reads no network or user configuration and runs outside the cold start path. It probes copies, because Claude imports relative modules only inside the plugin root and the pinned folders must stay clean; directory-development mode is off, because it writes into plugin roots and fails the next inventory check.
- A slash command's write gate is held by the final write only, so paste settling never blocks Signals. Claude Code takes a return that arrives with the end of a paste as part of the paste, so the submit waits, and the whole write runs on the Terminal's input thread. `ESC` ends Claude Code's turn.
- A rewind is a program of its own, so nothing is typed into the Agent's Terminal, and its budget is under the shim's call timeout so the Door is told the outcome.
- A link lookup's bound is at least three times a real call's 3.8 s, and the call holds no lock.
- One-shot calls drop schemars' `$schema` key, which Claude Code refuses before any model call, ignore a closed input pipe from a CLI that answers without reading it, and wait on `kill` so no live call races the result.
- A settings error never quotes a value, since an `env` entry may be a secret.
- A retried tool report repeats its vendor id. Tool payload bounds are bytes with the cut mark included, summaries are characters, and a payload streams into a sink that never fails, keeping UTF-8 and escape state across writes.
- The SDK's initialize handshake lists commands without sending the Model a turn, and its stderr is drained so a chatty SDK never blocks. A listing reads only short records, drops a superseded request, shows a running program however old its file, refuses to retain a session read from elsewhere than local files, and places a session whose cwd exists elsewhere without opening its file.

### Reach

- The user's questions and permission prompts stay in the requesting Agent's Terminal (A3564a): no Agent types into a Terminal while its Agent waits on the user, and the Daemon never types an answer. An Agent's bytes complete before the write returns.
- An Agent may act on any node but itself (AP4), and may read its own pane but not write, kill or close it (AP9). A Terminal is readable by the Agent that owns it, sits in its Workstream or has it in Reach; an ownerless pane only by the Agent that started it (M13, B54).
- An Agent may not set a Route that lifts its own hold (M14).

### Rail removal

- Children are reparented before a delete, because a child's row pointing at a removed id fails its foreign key; reparenting detaches every survivor, so selected children then go before their ancestors.
- An undo applies the changeset with triggers off, since it already holds every trigger's effect, and later siblings reconnect first because they anchor the earlier ones.

### Worktrees

- Writes use the `git` command with no shell, so the user's hooks and config apply; `git2` stays rejected for writes because its rebase reports conflicts differently, and reads fall back to `git` where `git2` cannot open the repository or the Project is on a Machine.
- One `git` command runs at a time per Project, so concurrent provisions never fail on `index.lock`. One budget covers the lock wait and every command of an App-facing call, kept under the App's call bound; cleanup and rollback get a fresh budget, optional reads never queue behind it, and Landing's check and hooks have no deadline. A waiter that wakes past its deadline wakes the others.
- Command output goes to files, so no pipe fills and no inherited hook pipe keeps collection alive, and the whole process group is killed, because a hook or ssh can outlive git. Network calls hold no runner lock.
- An adopted Worktree's directory, branch and commits are never deleted (G12), and neither is a branch that existed before its plan (HU8) or one roundup did not record; the recorded name stays so an undo can make the branch again.
- A provision writes a fresh ownership ref, so a stale recovery plan cannot claim a later reservation. Retrying removes only a clean checkout or one cut short (G2b); git locks an unfinished checkout `initializing`, any other lock is someone's, and git writes the index last. Older git reports a missing ref as 128. The folder's size never counts against a budget.
- A resume takes the folder as it is, registering again one git lost track of without touching a working file.
- Counting what is unlanded follows the branch, the recorded branch and the folder's `HEAD`, skips patches the Base's upstream holds, ignores `.roundup/` entries, and keeps a folder git cannot read as work.
- Removal keeps folders and branch tips until the SQLite commit succeeds. Work is saved before the folder moves, through a temporary index so a conflict or lock never fails the save; the backup is a sibling on the same filesystem, is recorded before the move and is restored without running git inside it. A save is stale only while a present folder is clean, and its wrapper commit has the folder's `HEAD` as first parent.
- A folder is renamed aside before deletion, deletes run in turn (four at once took 1.3 to 2 times the CPU), and a Fork leaves another App's leftovers alone. The listed path is read while a symlinked parent still resolves. A rename onto an existing directory is refused even when empty, and a copy sets directory modes deepest first.
- A Spare folder is added empty and filled outside the runner's lock. A parked, detached directory holds no Agent work.
- A read's stamp is taken before git runs, so a move during the read shows at the next one. A hold is listed as folding before `dirty` is released, and marked before its ask ends, so no reader sees neither state.

### Comparison and call paths

- A comparison marks no file `landed`, which costs git children per file. It opens and validates a path before git, so no read follows an escaping link, uses literal pathspecs, hashes a symlink as its link text, and treats a NUL in the first 8000 bytes as binary. One missing file fails a whole hash batch.
- git prints raw records, then numstat, then the patch; a rename's numstat row has an empty path followed by both names; output is not trimmed, since a path may end in whitespace. `git grep` exits 1 when nothing matches.
- A repeat scan reads changed files first, so a stop at its bound still covers them.
- One call-path trace runs at a time, so a temporary directory found is an interrupted export; the oldest is evicted first. The old side resolves packages through the new tree's `node_modules`.
- rust-analyzer answers call hierarchy as empty until it has loaded the workspace. Its servers get their own target directory and offline, locked cargo, so they take no lock the Agent needs. `tsc --lsp` exists from TypeScript 7, a rustup proxy may exist without its component, and a cycle nothing outside calls starts at its first function.

### Small facts

- `Slot` holds `Run` unboxed, to avoid indirection at every site.
- `comm` in `/proc/<pid>/stat` may hold spaces and parentheses, so it is cut after its last `)`.
- `gh` remotes in SCP syntax are not URLs, a signalled `gh` is never passing, and its descendants die with the group so the reader ends.
- Process snapshot and background times are Unix milliseconds, PR read times Unix seconds, repeat ranges are 1-based inclusive, and call ranges 0-based.

### Clearing finished work

- A Door's clear check reads stored records and the Worktree's git state only, and starts or stops nothing (SCL8673a).
- A clear stops only finished Agents, keeps their removal for `rail.restore`, and leaves a landed Worktree on disk with its record (SCL8673b).

### Skills and plugin bundle

- The Skills list never offers `model`, `effort`, `compact` or `clear`, under a plugin prefix or not, because each changes the Agent's model, effort or context (P9).
- Claude Code's `installed_plugins.json` holds one object per plugin in version 1 and a list of them in version 2.
- The moo.md plugins ship inside the binary, byte for byte, for Claude Code and agy: reading them needs no network or user configuration, and every asset is verified against the pinned archive before delivery.
- A Machine cannot read this Mac's disk, so it is sent the plugin files as bytes.

### Orders, locks and the Wiring seam

- Agents takes the capabilities it cannot build as one `Wiring` trait, so a missing one fails to compile.
- A failed or timed-out Context read leaves the first Steer unchanged.

### Start, reopen and reattach

- A starting row is announced before its Worktree, config and launch steps run.
- A failed launch cleanup keeps its Worktree ownership record, so a reopen recovers it and deletes nothing unrelated.
- A reopened Daemon reattaches an Agent's live program from its owner record, launching nothing and typing nothing, so no rollback can stop the program; a Terminal the client owns directly has no record.
- A program listed live by the Terminal core outranks a saved end Status, and the Channel read before the exit stands with no new deadline.
- The reopened Daemon also answers on the sockets retained programs inherited, so their hooks and MCP still reach it.
- A core that cannot be reached at open leaves each start to read its live list.
- A reattached run with no saved Status or `starting` has no start ack to wait for, so the Channel deadline settles it to `idle` with a `missing` Channel.
- A failed Resume still holds its Terminal, so it counts as a live Agent.

### Owned changes

- Owned changes list only written files that differ from the merge base, run no command that writes, and open no path the caller names.
- A main checkout lists from the recorded start commit, since no Worktree keeps the Agent's commits apart there.
- An Agent older than recorded starts lists from where the branch stood when its oldest written file was last modified, the first write having left no time.

### Removal, bounds and shared state

- A node is marked `Starting`, and unmarked on failure, in the Rail critical section that creates or reserves it, so `agent.stop` never finds a starting node unmarked.
- Removal excludes Door starts until its Rail transaction has committed.
- Adapters stamp Statuses and watchers time Ticks by one clock, so they never disagree about when a hold ends.
- A kill waits for the Terminal's exit event only so long: a background child that ignores SIGHUP keeps the PTY open, and the wait stays well above the kill grace and the reader thread's delay under load.
- A clean exit took 0.6 to 2.1 s in every state tried, so a hung or dialog-blocked Claude Code is killed after the longer bound.
- A Door start waits less for its ack than a Resume does, because the bound on the whole call also covers the rollback.
- A first prompt's receipt and `prepared` bounds are apart from the Steer bound.
- An import's publication lock is held through the automatic launch, so a concurrent commit returns the published source instead of launching it twice.
- A release failure after publication does not undo success, and the next open retries the release.
- A failed launch of a published import stays resumable after the external original is deleted.
- The stop-overlap test proves overlap by holding the kill at entry and release, not by how the OS hangs up a PTY, and waits a time bound where a parked shutdown has no completion signal.

## Why

Comments are banned (T9440a), and these reasons must outlive them. The code carries no pointer to this record.
