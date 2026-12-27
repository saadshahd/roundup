# What backs the pretend programs

Each row is something the pretend Claude Code (`src/claude.rs`), Codex (`src/codex.rs`), OpenCode (`src/opencode.rs`), agy (`src/agy.rs`) or
herdr-core (`src/core.rs`) does that decides whether an order is lost or comes twice. **matches**: a recording or the vendor's documentation says so. **fixed**: it did something else until 2026-12-26.
**differs**: known to be wrong, and why that harms no story. **unknown**: nothing settles it; do not trust a failure that rests on it.

`docs/<page>` is `https://code.claude.com/docs/en/<page>`, read on 2026-12-26. `inbox/` is `crates/agents/tests/fixtures/inbox/`.
Tests are in `src/claude/tests.rs` and `src/engine/tests.rs`.

## An order reaches Claude Code

| # | What the pretend one does | Evidence | |
|---|---|---|---|
| 1 | Takes a note on `--messaging-socket-path`: a line with the token, then a line for each note | `inbox/2.1.302/`; `docs/adr/0015-messages-delivery-rules.md:26` | matches |
| 2 | A note to an idle agent starts a turn; its transcript line is `type:user` with `origin.kind:peer` and the `msg_id` | `inbox/2.1.302/transcript.jsonl`; test `a_note_is_recorded_as_a_turn_when_idle_and_as_an_attachment_mid_turn` | matches |
| 3 | A note to a busy agent waits inside Claude Code and reaches the model between two tool calls, as a `queued_command` attachment | the same; `docs/cross-session-messaging` | matches |
| 4 | Drops a note equal to the last one of the same sender within 30 s, and says nothing. It used to compare with the last note of any sender | `inbox/2.1.{302,316,358}/repeats.json`; `scenarios/inbox-repeats.md` B5763a; two tests `b5763a_…` | fixed |
| 5 | Does not compare `msg_id`: the same id 33 s later is a second turn. ADR 0015 calls `msg_id` a dedupe key, and `crates/rup/tests/e2e/fake_claude.py` acts so | `inbox/2.1.358/repeats.json`, last row | matches |
| 6 | Runs the `UserPromptSubmit` hook for a note in half of the worlds | For: `docs/hooks` under UserPromptSubmit. Against: `docs/adr/0032-agents-ordering-and-limits.md:40,135` | unknown |
| 7 | A note's line that ends without a newline, as when the Daemon dies in the write, is ignored | none | unknown |
| 8 | A note in its socket or its queue is gone when it exits or is killed | none | unknown |
| 9 | Accepts any number of notes. The real one queues at most 50 | `docs/cross-session-messaging` | matches below 50, which no story reaches |
| 10 | Takes a note in every permission mode. The real one holds a note for the user when the receiver skips permissions and the sender does not; the Daemon names the receiver's own mode as `from-mode` | `docs/cross-session-messaging`; ADR 0015 | matches for roundup's notes |
| 11 | The first order is a note after `SessionStart`, never an argument | `crates/agents/src/claude_code/start_context.rs`; that is roundup's code, which runs for real | matches |

## Text typed into the terminal

`ask_bar`, `new_order` and `next_day` have the Daemon type; `urgent` has the user interrupt a turn. `src/composer.rs` (12, 13) takes the
text for all four programs.

| # | What the pretend one does | Evidence | |
|---|---|---|---|
| 12 | A bracketed paste keeps its newlines in the composer; Enter submits | `spikes/hooks-state/log.run1.jsonl`; `scenarios/control.md` H20 | matches |
| 13 | Text pasted without Enter stays in the composer after the Daemon dies, and the next paste is added to it | That the program lives on: `spikes/herdr-core-client/REPORT.md` Q7. That the text stays: `docs/control-channel.md:35` | matches |
| 14 | A submit shows ◐, then runs `UserPromptSubmit`, then starts the model | `spikes/hooks-state/screen.run4.jsonl:26-28`; test `a_turn_runs_its_hooks_and_titles_in_the_recorded_order` | fixed (title came last) |
| 15 | Text submitted mid-turn waits, and reaches the model between two tool calls. It used to wait for the end of the turn | `docs/interactive-mode` on queued messages | fixed |
| 16 | That text runs no `UserPromptSubmit` and is a `queued_command` attachment without an origin | none | unknown |
| 17 | Escape in a tool ends the turn: no `Stop`, one ✳ title, and the `Interrupt` hook since 2.1.335 | `spikes/hooks-state/log.run4.jsonl`; `docs/hooks`; test `escape_in_a_tool_ends_the_turn_as_recorded` | matches |
| 18 | Escape while `UserPromptSubmit` runs does nothing. The real one puts the text back in the composer | `docs/hooks` under UserPromptSubmit | differs; the user of `urgent` interrupts seconds into a turn, after that hook |

## Hooks and the transcript

| # | What the pretend one does | Evidence | |
|---|---|---|---|
| 19 | `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Stop`, in this order, with the titles between them | `spikes/hooks-state/log.run1.jsonl`, `screen.jsonl`; the same test as row 14 | fixed (✳ came after `SessionStart`) |
| 20 | Waits for each hook; the prompt goes to the model after `UserPromptSubmit` ends | `docs/hooks` on SessionStart and UserPromptSubmit | matches |
| 21 | A hook that hangs is ended at its `timeout`, its output dropped, and the prompt still reaches the model. Every hook of roundup sets 5 s | `docs/hooks` on timeouts | matches |
| 22 | Ignores a hook's exit status. The real one blocks the prompt on 2 | `docs/hooks` on exit codes. `rup` exits 2 only for wrong usage (`crates/rup/src/main.rs:77`) | matches for roundup's hooks |
| 23 | Has no transcript before its first prompt | `docs/adr/0032-agents-ordering-and-limits.md:222,284` | matches |
| 24 | Writes a transcript line after the fact, in the background. It used to write at once | `docs/hooks` on `transcript_path`: "written asynchronously and may lag" | fixed |
| 25 | That lag is 5 to 200 ms | none | unknown |
| 26 | A kill in that lag loses the line, though the model has the text | follows from row 24; never seen | unknown |
| 27 | `--resume` reads the transcript back, keeps the session id and tells `SessionStart` `resume`; with `--fork-session` a new id and `fork` | `docs/sessions`; `docs/hooks` on SessionStart | fixed (`fork` was `resume`) |
| 28 | `--resume` of a session without a transcript ends with "No conversation found with session ID" | `docs/sessions` | matches |

roundup never passes `--session-id`, so the pretend one does not know it.

## The end

| # | What the pretend one does | Evidence | |
|---|---|---|---|
| 29 | Three Ctrl+C 100 ms apart end it with status 0 from idle, with a draft and mid-turn. It used to ignore them, so every quit became a kill after 5 s | `docs/adr/0032-agents-ordering-and-limits.md:37` (2.1.302); `docs/interactive-mode`; test `three_exit_keys_end_it_cleanly_from_every_state` | fixed |
| 30 | That takes 0.4 to 1.9 s after the last key | the same ADR, line 393: 0.6 to 2.1 s in all | fixed |
| 31 | Then `SessionEnd` runs with `prompt_input_exit` | `spikes/hooks-permission/REPORT.md`; `scenarios/ended-run-signal.md` | fixed |
| 32 | The transcript is complete before `SessionEnd` runs | none | unknown |
| 33 | A kill is SIGHUP to its process group; the exit carries `signal=1`. It used to be SIGKILL | `spikes/herdr-core-client/REPORT.md` Q7 | fixed |
| 34 | On that SIGHUP it dies at once: no `SessionEnd`, no last transcript lines | none | unknown |
| 35 | An agent's own work (sub-agents, tools) dies with it | A child that ignores SIGHUP outlives it (`docs/adr/0032-agents-ordering-and-limits.md`, "A kill waits…"); no story has one | matches otherwise |

## The terminal host

| # | What the pretend one does | Evidence | |
|---|---|---|---|
| 36 | The host and its terminals outlive the Daemon, by kill or by exit, with the same ids and processes | `spikes/herdr-core-client/REPORT.md` Q7, Q13 | matches |
| 37 | Bytes that it took arrive in order; a paste and the Enter after it are two writes, and a kill can fall between them | the same, Q6 | matches |
| 38 | A viewer that comes back gets a repaint of the screen, not the missed bytes | the same, Q4 and "Still unsolved" | matches |
| 38a | That repaint has the last OSC 7501 report of the program and of each of its parts, unless it took them back | measured with herdr-core 0.1.21, the published build: a new `terminal.attach` paints one record for each that still holds | matches |
| 39 | The exit status comes on the stream's CLOSE and stays readable in `terminal.get` | the same, Q7 | matches |
| 40 | `terminal.run` whose caller dies before the answer still starts the program | none. herdr-core's source is not in this repository, and the recordings are of 0.1.18 | unknown |
| 41 | The host itself never fails or restarts | none; no story harms it | unknown |

`link.rs`, `stage.rs`, `resident.rs` and `stand_in` only carry bytes between the world and its processes, and stand for no real program.

## Codex

`src/codex.rs`. Paths are in `codex-rs/` of `openai/codex` at `2c3aa99b`, which is newer than the recordings in
`crates/agents/src/codex/recorded/` (0.174.0 and 0.177.4). Tests begin with `codex_`.

| # | What the pretend one does | Evidence | |
|---|---|---|---|
| C1 | Takes the first order as an argument, so it is not lost when the Daemon dies after the start, and works on it at once | `tui/src/cli.rs:28` | matches |
| C2 | Runs `UserPromptSubmit` before it records the prompt, so a Codex killed in between has told the Daemon of a prompt that its history lacks | `core/src/session/turn_recording.rs:195-250` | matches |
| C3 | Text entered during a turn waits in its memory only, and the model reads it before its next step, in the same turn, after a `UserPromptSubmit` of its own | `tui/src/chatwidget/input_flow.rs:150-190`; `core/src/hook_runtime.rs:776-823` | matches |
| C3a | Text entered in the 5 to 40 ms before a turn takes more text becomes a turn of its own | `tui/src/chatwidget/input_submission.rs:707`; the time is a guess | unknown, the time |
| C3b | Text entered after the `Stop` hook has answered keeps the turn going; after a failed step it is in the history, but no turn runs on it until the next | `core/src/tasks/mod.rs:696,735`; `core/src/session/tests.rs:12469` | matches |
| C4 | After Ctrl+C waiting text is back in the prompt line and is not sent. After Escape it is sent at once as one new turn | `tui/src/chatwidget/input_restore.rs:509-640`; `interaction.rs:410-437` | matches |
| C5 | A `Stop` hook that blocks makes its reason the next input of the same turn, and the next `Stop` has `stop_hook_active` | `core/src/session/turn.rs:1055-1090`; `recorded/stop_continued.json`; test | matches |
| C5a | A `Stop` hook past its time blocks nothing | `hooks/src/engine/command_runner.rs:346-389` | matches |
| C6 | Enter after a bracketed paste submits. The real one takes Enter within 120 ms of single typed keys for a newline | `tui/src/bottom_pane/paste_burst.rs:158-168` | differs; roundup pastes |
| C7 | Ctrl+C throws a draft away; with none it stops the turn, which gets 100 ms; with no turn it quits | `tui/src/chatwidget/interaction.rs:860-915`, `bottom_pane/mod.rs:274,1218-1255`; `core/src/tasks/mod.rs:83` | matches |
| C8 | Tells its state in OSC 7501, on a change only: `working`, then `done` after a turn, `error` after a failed one, `idle` after a stopped one, `clear` at its end | `tui/src/terminal_program_status.rs:209-310`, `chatwidget/status_surfaces.rs:339-365`. No recording has it | matches the source |
| C9 | `done` and `error` stay until the first key, paste or click, which makes them `idle` | `tui/src/app.rs:1056-1060`, `chatwidget/status_surfaces.rs:357` | matches the source |
| C10 | Hooks have the recorded fields and order | `recorded/interrupted.json`; test `codex_runs_its_hooks_as_recorded_…` | matches |
| C11 | Has no session file before its first prompt, and `resume` without the file ends with "No saved session found" and status 1 | `rollout/src/recorder.rs:943,1967`; `tui/src/lib.rs:1706`; the status is a guess | unknown, the status |
| C12 | A SIGHUP ends it at once, with what waited in its memory | no handler in the source; never seen | unknown |
| C13 | A session file is written at once. The real one has a writer of its own | `rollout/src/recorder.rs` | differs; roundup never reads it |
| C14 | Gives its tool servers the whole environment. The real one gives a few names and what the configuration names | `rmcp-client/src/utils.rs:16,163` | differs; `rup mcp` reads only `RUPD_SOCKET`, which is named, and `HOME`, which is among the few |

## OpenCode

`src/opencode.rs`. Paths are in `packages/` of `sst/opencode` at `a01b34a0` (2.6.7). roundup's plugin is JavaScript and is not run: the pretend
one reads its values and does what its code says, and stops the run when a line that it stands for has changed.

| # | What the pretend one does | Evidence | |
|---|---|---|---|
| O1 | Keeps a prompt in its database from the moment it admits it, waiting ones too, so it outlives a kill | `core/src/session/inbox.ts:334`. The database syncs little (`synchronous = NORMAL`), and in a power loss the pretend one keeps all | matches; unknown for a power loss |
| O2 | A second prompt with an id that it has gives the first one back and starts nothing | `core/src/session/inbox.ts:165-192`; `scenarios/typed-delivery-guard.md` OP4 (2.5.1); test `opencode_works_on_a_queued_prompt_once_…` | matches |
| O3 | A turn that a kill cut off does not go on after a restart, and a prompt that waited goes on only with the next one. A service of OpenCode's own would go on by itself (this row said so until 2026-12-26), but roundup starts it `--standalone`, with no such service | `server/src/process.ts:201-203,368-379`; `core/src/session/execution/restart.ts:112-130`; `cli/src/server-process.ts:88,237-243` | matches the source; no recording |
| O4 | Text submitted in its terminal during a turn steers that turn | `tui/src/component/prompt/index.tsx:1257` | matches |
| O5 | A prompt of roundup's plugin waits until the work before it is done; each is worked on alone, with no pause and no change of state in between | `core/src/session/runner/llm.ts:100-260`, `run-coordinator.ts:64-240` | matches |
| O6 | The plugin hears of a prompt before the database has it. Its answer to roundup comes after the database has it | `core/src/session/session.ts:173-214`; `crates/agents/src/opencode/launch.rs`, `plugin_script` | matches |
| O7 | The whole server stands still while the plugin waits for `rup`, 5 s at most | `spawnSync` in the plugin's code; the server has one thread | matches |
| O8 | A stopped turn leaves what waits in the database until something new comes; a failed one goes on with it | `core/src/session/doorbell.ts`, `run-coordinator.ts:64-240` | matches |
| O9 | Its state is `idle` after every turn, a failed one too | `tui/src/context/program-status.ts`, `session-tabs.tsx:206-236` | matches |
| O10 | Escape stops a turn when it is pressed twice in 5 s. Ctrl+C throws a draft away, else it quits, mid-turn too | `tui/src/component/prompt/index.tsx:597-625`; `config/keybind.ts:48,211` | matches |
| O11 | `--prompt` is sent by itself 0.1 to 1.5 s after the plugin is there | `tui/src/routes/home.tsx:45-84`; the time is a guess | unknown, the time |
| O12 | A session that is not there ends it with status 1 | none | unknown |

## agy

`src/agy.rs`. Its source is not public, so all is from `crates/agents/src/agy/recorded/` (1.5.25 to 1.6.1) and `scenarios/agy.md`. Tests begin
with `agy_`.

| # | What the pretend one does | Evidence | |
|---|---|---|---|
| A1 | Takes the first order in `--prompt-interactive=` and works on it at once | `recorded/routine_tool.json` | matches |
| A2 | `idle`, `working`, `SessionStart`, `PreInvocation` before each question to the model, `done` with the last words, then `Stop` | the same; test `agy_runs_a_tool_as_recorded` | matches |
| A3 | A `Stop` hook that answers `continue` makes its reason the model's next input, and the next `Stop` has `continuationActive`; `lastUserInput` stays the old one | `recorded/later_calls.json`; test `agy_goes_on_with_…` | matches |
| A4 | Text entered during a turn waits in its memory and becomes the next turn | none | unknown |
| A5 | Escape and Ctrl+C stop a turn and drop nothing that waits; with no turn the second Ctrl+C quits, with status 0 | none | unknown |
| A6 | A SIGHUP ends it at once, with what waited in its memory | none | unknown |
| A7 | `--conversation` with an id that it lacks ends it with status 1 | none | unknown |
| A8 | A failed turn tells `done`, then `Stop` with `ERROR` | `recorded/README.md` has the hook; the state is a guess | unknown, the state |
| A9 | `done` stays until the next turn. If a key takes it back, as with C9, it does not | none; roundup takes the state from the `Stop` hook here, so nothing rests on it | unknown |

No pretend agent runs the hooks of the moo plugins (they start node, and carry no order), asks for a permission, or answers a question.

## The recordings that would settle the unknowns

Each is one run on a Mac with the current program and a throwaway folder; those of Claude Code with the hooks of
`spikes/hooks-state/settings.json`, the others with roundup's launch files and the output of the terminal kept.

| Row | Do this |
|---|---|
| 6 | Send one note to an idle session and one to a busy session through the socket; keep the hook log |
| 7 | Send the token's line and a note without its newline, close the socket; keep the transcript |
| 8 | Send two notes during `sleep 30`, press Ctrl+C three times at once, `--resume`; keep the transcript and see if the notes are in it |
| 16 | Type a text and Enter during `sleep 30`; keep the hook log and the transcript |
| 25, 32 | Have each hook log its time and the size of `transcript_path`, and run `fs_usage` on that file, over one turn and one exit with Ctrl+C |
| 26 | Send a note to an idle session and `kill -9` it as soon as the title shows ◐, 20 times; count the transcripts without the note |
| 34 | `kill -HUP` a session mid-turn; keep the hook log and the transcript |
| 40 | `kill -9` a client straight after it writes `terminal.run`, 20 times; then list the host's terminals |
| C3a | Enter two texts 10 ms apart in an idle Codex, 20 times; count the turns in the hook log |
| C8, C9 | Let one turn end and press nothing for a minute, then press one key; keep the OSC 7501 reports with their times |
| C11 | `codex resume` with an id that no session has; keep the screen and the exit status |
| C12, O3, A6 | Enter a second text during `sleep 30`, close the terminal, resume; see whether each text is in the history and is worked on |
| O1 | Cut the power of a virtual machine just after the plugin answered `ok`, 20 times; count the prompts that are gone |
| O11, O12 | Start with `--prompt`, and with `--session` of an id that is not there; keep the terminal with times, and the exit status |
| A4, A5 | Enter a text during `sleep 30`; then, in a second run, press Escape, and in a third Ctrl+C; keep the hook log and the screen |
| A7 | `agy --conversation` with an id that is not there; keep the screen and the exit status |
| A8 | Cut the network in a turn; keep the OSC 7501 reports and the hook log |
| 41 | `kill -9` the host with one session open; see whether the session lives and what the next host lists |

## Three failures checked against this table

All are of the story `send_restart`, seed 1, and came again after the fixes above.

- **The first order lost** (Daemon killed after an agent starts, before its first order is written): possible. The agent lives on (36) and has no
  order (11), and only the dead Daemon's memory had it ready to send. The new Daemon marks it `uncertain` in `instruction_deliveries`
  and does not send it.
- **An order shown as delivered that never arrived** (Daemon killed before the write to the inbox): possible, and no pretend part has a say.
  `crates/messages/src/inbox.rs:300` commits the mark "in flight" and `:306` writes the note after it. The new Daemon takes the mark for a
  write (`failure.rs`, `restore`), and the next turn counts as its receipt.
- **The first order twice** (quit within about a second of the first order): possible. The recorded failure showed an agent killed after 5 s,
  which was wrong (29), but with clean exits the order still comes twice. With no transcript before the first prompt (23) the Daemon cannot
  watch one yet, and at the end of the run `crates/messages/src/store.rs:759` clears the mark "in flight" and gives the note to the next run,
  without a look at the transcript that has it.
