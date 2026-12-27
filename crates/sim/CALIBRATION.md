# What backs the pretend programs

Each row is something the pretend Claude Code (`src/claude.rs`) or herdr-core (`src/core.rs`) does that decides whether an order is lost or comes twice. **matches**: a recording or the vendor's documentation says so. **differs**: known to be wrong, and why that harms no story. **unknown**: nothing settles it; do not trust a failure that rests on it.

`docs/<page>` is `https://code.claude.com/docs/en/<page>`, read on 2026-12-26. `inbox/` is `crates/agents/tests/fixtures/inbox/`. Tests are in `tests/claude.rs`.

## An order reaches Claude Code

| # | What the pretend one does | Evidence | |
|---|---|---|---|
| 1 | Takes a note on `--messaging-socket-path`: a line with the token, then a line for each note | `inbox/2.1.302/`; `docs/adr/0015-messages-delivery-rules.md:26` | matches |
| 2 | A note to an idle agent starts a turn; its transcript line is `type:user` with `origin.kind:peer` and the `msg_id` | `inbox/2.1.302/transcript.jsonl`; test `sim23_a_note_is_a_turn_when_idle_and_an_attachment_mid_turn` | matches |
| 3 | A note to a busy agent waits inside Claude Code and reaches the model between two tool calls, as a `queued_command` attachment | the same; `docs/cross-session-messaging` | matches |
| 4 | Drops a note equal to the last one of the same sender within 30 s, and says nothing. | `inbox/2.1.{302,316,358}/repeats.json`; `scenarios/inbox-repeats.md` B5763a; two tests `sim23_…` | matches |
| 5 | Does not compare `msg_id`: the same id 33 s later is a second turn. ADR 0015 calls `msg_id` a dedupe key, and `crates/rup/tests/e2e/fake_claude.py` acts so | `inbox/2.1.358/repeats.json`, last row | matches |
| 6 | Runs no `UserPromptSubmit` hook for a note | For: `docs/adr/0032-agents-ordering-and-limits.md:40,135`. Against: `docs/hooks` under UserPromptSubmit | unknown |
| 7 | A note's line that ends without a newline, as when the Daemon dies in the write, is ignored | none | unknown |
| 8 | A note in its socket or its queue is gone when it exits or is killed | none | unknown |
| 9 | Accepts any number of notes. The real one queues at most 50 | `docs/cross-session-messaging` | matches below 50, which no story reaches |
| 10 | Takes a note in every permission mode. The real one holds a note for the user when the receiver skips permissions and the sender does not; the Daemon names the receiver's own mode as `from-mode` | `docs/cross-session-messaging`; ADR 0015 | matches for roundup's notes |
| 11 | The first order is a note after `SessionStart`, never an argument | `crates/agents/src/claude_code/start_context.rs`; that is roundup's code, which runs for real | matches |

## Text typed into the terminal

`src/composer.rs` takes the text (12, 13).

| # | What the pretend one does | Evidence | |
|---|---|---|---|
| 12 | A bracketed paste keeps its newlines in the composer; Enter submits | `spikes/hooks-state/log.run1.jsonl`; `scenarios/control.md` H20 | matches |
| 13 | Text pasted without Enter stays in the composer after the Daemon dies, and the next paste is added to it | That the program lives on: `spikes/herdr-core-client/REPORT.md` Q7. That the text stays: `docs/control-channel.md:35` | matches |
| 14 | A submit shows ◐, then runs `UserPromptSubmit`, then starts the model | `spikes/hooks-state/screen.run4.jsonl:26-28`; test `sim22_a_turn_runs_its_hooks_and_titles_in_the_recorded_order` | matches |
| 15 | Text submitted mid-turn waits, and reaches the model between two tool calls. | `docs/interactive-mode` on queued messages | matches |
| 16 | That text runs no `UserPromptSubmit` and is a `queued_command` attachment without an origin | none | unknown |
| 17 | Escape in a tool ends the turn: no `Stop`, one ✳ title, and the `Interrupt` hook since 2.1.335 | `spikes/hooks-state/log.run4.jsonl`; `docs/hooks`; test `sim22_escape_in_a_tool_ends_the_turn_as_recorded` | matches |
| 18 | Escape while `UserPromptSubmit` runs does nothing. The real one puts the text back in the composer | `docs/hooks` under UserPromptSubmit | differs; a story interrupts seconds into a turn, after that hook |

## Hooks and the transcript

| # | What the pretend one does | Evidence | |
|---|---|---|---|
| 19 | `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Stop`, in this order, with the titles between them | `spikes/hooks-state/log.run1.jsonl`, `screen.jsonl`; the same test as row 14 | matches |
| 20 | Waits for each hook; the prompt goes to the model after `UserPromptSubmit` ends | `docs/hooks` on SessionStart and UserPromptSubmit | matches |
| 21 | A hook that hangs is ended at its `timeout`, its output dropped, and the prompt still reaches the model. Every hook of roundup sets 5 s | `docs/hooks` on timeouts | matches |
| 22 | Ignores a hook's exit status. The real one blocks the prompt on 2 | `docs/hooks` on exit codes. `rup` exits 2 only for wrong usage (`crates/rup/src/main.rs:77`) | matches for roundup's hooks |
| 23 | Has no transcript before its first prompt | `docs/adr/0032-agents-ordering-and-limits.md:222,284` | matches |
| 24 | Writes a transcript line after the fact, in the background. | `docs/hooks` on `transcript_path`: "written asynchronously and may lag" | matches |
| 25 | That lag is 5 to 200 ms | none | unknown |
| 26 | A kill in that lag loses the line, though the model has the text | follows from row 24; never seen | unknown |
| 27 | `--resume` reads the transcript back, keeps the session id and tells `SessionStart` `resume`; with `--fork-session` a new id and `fork` | `docs/sessions`; `docs/hooks` on SessionStart | matches |
| 28 | `--resume` of a session without a transcript ends with "No conversation found with session ID" | `docs/sessions`; test `sim22_it_resumes_a_session_it_knows_and_no_other` | matches |

roundup never passes `--session-id`, so the pretend one does not know it.

## The end

| # | What the pretend one does | Evidence | |
|---|---|---|---|
| 29 | Three Ctrl+C 100 ms apart end it with status 0 from idle, with a draft and mid-turn. | `docs/adr/0032-agents-ordering-and-limits.md:37` (2.1.302); `docs/interactive-mode`; test `sim22_three_exit_keys_end_it_cleanly_from_every_state` | matches |
| 30 | That takes 0.4 to 1.9 s after the last key | the same ADR, line 393: 0.6 to 2.1 s in all | matches |
| 31 | Then `SessionEnd` runs with `prompt_input_exit` | `spikes/hooks-permission/REPORT.md`; `scenarios/ended-run-signal.md` | matches |
| 32 | The transcript is complete before `SessionEnd` runs | none | unknown |
| 33 | A kill is SIGHUP to its process group; the exit carries `signal=1`. | `spikes/herdr-core-client/REPORT.md` Q7 | matches |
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

`link.rs`, `stage.rs`, `resident.rs` and `stand_in.rs` only carry bytes between the world and its processes, and stand for no real program.
