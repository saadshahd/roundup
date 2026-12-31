# A quiet Agent sleeps, and wakes where it stopped (ASL)

Modules: `crates/contracts` and `crates/agents` (the end, the timers, the kept output), `crates/messages` and `crates/rupd` (wakes, asks, restart), `apps/desktop/src/rail` and `apps/desktop/src/terminal` (row, bar). Ids: ASL1–ASL18. Work orders: the four in "Order of work", not filed yet. Terms: Agent, Job, Open Job, Consult, Mode, Door, Terminal, Attempt, Status, Kind, Wait, Resume, End cause, Steer, Message (`GLOSSARY.md`); **asleep** is new and enters `GLOSSARY.md` with the first work order. Principles: P1, P7, P9, P11, P17. Adds no RPC method.

A quiet Agent's program holds 250 to 450 MB for hours. On 2026-12-31 one Project had 17 quiet programs holding 6.03 GB, while the Mac had 33.6 GB in swap. The user approved this design the same day: roundup ends the quiet program, keeps the Agent, and brings the same conversation back when something needs it.

**Asleep** means: roundup ended the Agent's program because the Agent was quiet; the Agent has not finished. It is an End cause, never a Kind.

## Changes to other scenarios

Each work order edits the older text it changes, in the same PR. Until then the older text describes `main`.

| Scenario | Now | With this file |
|---|---|---|
| ISE8838a (`idle-session-end.md`) | only a reported Job ends; End cause `idle` | keeps its 10 minutes; ASL1 adds the other Agents; the cause is `asleep` |
| ISE8838b | a Consult and a Door are kept | they sleep by ASL1; its other guards stay and ASL2 adds more |
| ISE8838c | the row shows an idle end | ASL15 |
| ISE8838d | a Message resumes a Job, `agent.prompt` too | ASL7 and ASL8, for every asleep Agent |
| ISE8838e | an ended Agent's own Terminals close | unchanged; a sleep is such an end |
| ISE8870a | a user's prompt resumes an idle-ended Job | ASL8, for every asleep Agent |
| SAC3 (`stopped-agent-cause.md`) | a Door with no program shows the stopped text | an asleep Door shows ASL16 instead |
| U8892 (`terminal-emulator-release.md`) | an ended Terminal's hidden emulator is released | unchanged; ASL16 draws again from the Daemon's kept output |

## Checks on main

At `93b2d47f592`; `hand/sleep-prereqs` changes 2, 5 and 6.

1. `crates/agents/src/jobs.rs`, `IDLE_END_AFTER` and `Agents::end_idle_jobs`: ends only a reported Job, after 600 s; reads the user's last input and the prompt line. `crates/rupd/src/idle_end.rs` runs it every 15 s.
2. `crates/agents/src/resume.rs`, `ROUNDUP_STOPPED_LINE`: a resume with no text sends this line as the first prompt, so it spends a turn.
3. `crates/agents/src/ending.rs`, `Shared::end_with`: records the cause, sets Kind `done` with the label `exited by signal: ended by idleness`, and detaches the Terminal, so the row no longer names its output.
4. `crates/terminal/src/output.rs`, `LOG_BYTES`: each Terminal keeps its last 1 MiB of output in the Daemon's memory, after its program ends too; a Daemon restart loses it.
5. `crates/messages/src/send.rs`, `ended_by_idleness`: matches that label text.
6. `crates/rupd/src/wake.rs`: skips a waiter whose Kind is `done`, so an ended Agent's wake request never reaches it. `crates/agents/src/rail_view.rs` drops the End cause after a Daemon restart.
7. `crates/rupd/src/ask_holds.rs`: a Door with no `terminal_id` counts as stopped, so an Agent that asked it a question turns `needs-you`.
8. `crates/messages/src/delivery.rs`, `reopens`, and `digest/state.rs`, `is_end`: a `terminal_id` means a live program; Kind `done` means finished.
9. `apps/desktop/src/rail/RailRow.tsx`, `idleEnd`: matches the label text. `rail/doorState.ts`, `doorStateOf`: any ended Door is `stopped`. `switcher/SearchRow.tsx`, `isEnded`: any End cause is an end.

## Falling asleep

**ASL1 a quiet Agent sleeps after the time its work allows.** Given a `claude-code` Agent on this Mac with a live program and a saved conversation, when it has been quiet for the time in the first row that fits, then the Daemon ends its program with End cause `asleep`; one second earlier it does not:

| Agent | Quiet time |
|---|---|
| Kind `blocked`, any role: it waits on a wake request, another Agent's answer or a Todo | 30 minutes |
| a Job whose current Attempt has reported | 10 minutes |
| an Open Job, a Consult or a Mode | 30 minutes |
| a Door, or an Agent the user started that has none of these roles | 90 minutes |

Quiet time runs from the later of the last Status change and the user's last input in its Terminal. A report or a change of row does not restart it. The four times are constants in one table in `jobs.rs`, with no setting. The program, its children and `rup mcp` are gone within A17's bound. Test: `asl1_each_agent_sleeps_at_its_own_time` (`crates/agents/tests/scenarios/asl.rs`): one case per row, one more for the user-started Agent, on the paused tokio clock, finding processes by the pids the fake `claude` wrote.

**ASL2 an Agent in use stays awake.** Given an Agent past its time in ASL1, when any of these holds, then its program goes on, and it sleeps only once none holds and its quiet time has passed:

- (a) its Kind is `working`, which includes an open background task (SW11629b), or it has a Wait on a shell or a background Agent;
- (b) its Kind is `needs-you` (SAC2) or `error`;
- (c) its prompt line holds unsent text, or the Daemon cannot read that line;
- (d) the user typed in its Terminal within its quiet time;
- (e) the user typed in another Terminal it owns within the last 10 minutes;
- (f) its first prompt, a Steer or a Message is still on its way to it;
- (g) `can_resume` is false, so nothing could bring the conversation back.

An Agent's `terminal.write` is not the user typing. Test: `asl2_an_agent_in_use_stays_awake` (`crates/agents/tests/scenarios/asl.rs`): one case per letter, each asserting the pid lives one second past the time and, once the guard clears, that the Agent sleeps.

**ASL3 only Claude Code Agents sleep.** Given an idle `agy`, `opencode` or `codex` Agent, or an Agent on another machine, when two hours pass, then its program goes on. Test: `asl3_other_engines_stay_awake` (`crates/agents/tests/scenarios/asl.rs`).

**ASL4 input that races the sleep wins.** Given an Agent due to sleep, when the user types, or a Message or Steer arrives, after the pass chose it and before its program is told to end, then the Daemon reads ASL2 again under the lock that marks the end, and the program goes on. When a Message or Steer arrives after that mark, then it waits for the end and wakes the Agent (ASL7, ASL8); it is neither lost nor sent twice. Test: `asl4_input_racing_the_sleep_is_never_lost` (`crates/agents/tests/scenarios/asl.rs`): each input held at both sides of the mark.

## While asleep

**ASL5 sleeping is not finishing.** Given an Open Job, a Consult and a Door that fall asleep, one of them with a pending wake request, then for each:

- its Status keeps Kind `idle` or `blocked`, with the label `asleep` and `since` set to the moment it slept; the Finish count is unchanged;
- `ended_by` is `asleep`, `can_resume` is true and `terminal_id` is null;
- the one `agent.status` event has `ended: false`, and no `agent.completed` event follows;
- its name, order, parent, Workstream, Home, Worktree, conversation id, Todos, Waits, wake requests and pending Messages are unchanged;
- its parent gets no Message or digest entry, no "ended with no finding", and an Open Job stays open;
- no sweep, settle or clear takes its row or folder for being ended.

Tests: `asl5_a_sleep_keeps_the_agent_and_its_kind` (`crates/agents/tests/scenarios/asl.rs`), `asl5_a_sleep_tells_the_parent_nothing` (`crates/messages/src/tests/asl_tests.rs`), `asl5_settle_clear_and_sweep_leave_an_asleep_agent` (`crates/rupd/src/asl_tests.rs`).

**ASL6 a Daemon restart leaves it asleep.** Given asleep Agents, when the Daemon restarts or the App updates, then each still has ASL5's Kind, label, `since`, `ended_by`, Waits and pending Messages, and no program starts and no turn is spent. A stored cause `idle` from an earlier version reads as `asleep`. Test: `asl6_a_restart_keeps_asleep_agents_asleep` (`crates/rupd/src/asl_tests.rs`): reopens the same database, with one row holding the old cause; the fake launcher counts zero starts.

## Waking

**ASL7 a Message wakes it and arrives once.** Given an asleep Agent of any role in ASL1, when the user, an Agent or the Daemon sends it a Message, then the Message is saved as pending, the Daemon resumes the same conversation in the same folder, waits for `SessionStart`, and delivers the pending Messages once, in the order sent. An asleep Door counts as reachable: an Agent that asks it a question stays `blocked` and does not turn `needs-you`. Tests: `asl7_a_message_wakes_then_arrives_once` (`crates/messages/src/tests/asl_tests.rs`), `asl7_a_question_to_an_asleep_door_does_not_need_the_user` (`crates/rupd/src/asl_tests.rs`).

**ASL8 a prompt wakes it.** Given an asleep Agent, when the user or an Agent calls `agent.prompt` on it, then it resumes as in ASL7 and the text is its first prompt, sent once. A user's text that starts with `/` stays a user Steer. Test: `asl8_a_prompt_wakes_and_is_typed_once` (`crates/agents/tests/scenarios/asl.rs`): a user, an Agent and a `/` text.

**ASL9 its own wake request wakes it, by event or by deadline.** Given an Agent that called `agent_wake` and fell asleep, when a named Agent finishes, or when the request's time runs out, then the wake's Message is sent to it once and wakes it (ASL7). The request survives the sleep and a Daemon restart. Tests: `asl9_a_finished_agent_wakes_an_asleep_waiter`, `asl9_a_deadline_wakes_an_asleep_waiter` (`crates/rupd/src/asl_tests.rs`).

**ASL10 the Wake button brings back the prompt and spends no turn.** Given an asleep Agent, when the user clicks Wake, then `agent.resume` runs with no text, the conversation returns at its prompt, and the model receives no request (P9). Its Kind is the one it slept with, `label` is no longer `asleep`, and its quiet time starts again at the wake. Test: `asl10_wake_resumes_without_a_turn` (`crates/agents/tests/scenarios/asl.rs`): the fake `claude` records its arguments and its input.

**ASL11 nothing else wakes it.** Given an asleep Agent, when the user selects its row, opens or scrolls its output, types into its pane, or restarts the App or the Daemon; or an Agent reads its Status, screen, output or Todos; or a Todo or Pad of its changes with no Message sent; then no program starts. Typed keys go nowhere and are not kept. Tests: `asl11_reads_and_edits_start_nothing` (`crates/rupd/src/asl_tests.rs`), `asl11_selecting_or_typing_never_wakes` (`apps/desktop/src/terminal/asl_bar.test.tsx`): zero `agent.resume` and `terminal.write` calls.

**ASL12 a woken Agent is told it slept, in the same turn.** Given an asleep Agent woken by text the user did not write, when that text arrives, then one line stands before it, in the same turn: `roundup slept your idle program; the user did not interrupt you. Go on with your order.` The line is never a prompt of its own, comes once per wake, and never says roundup quit. A user's prompt or Message, and the Wake button, carry no such line. Test: `asl12_the_slept_line_rides_with_the_text` (`crates/messages/src/tests/asl_tests.rs`): an Agent's Message, a wake's Message, an Agent's prompt, a user's prompt, a user's Message.

**ASL13 wakes at the same moment make one program.** Given an asleep Agent, when a Wake click, two Messages and a deadline come before `SessionStart`, then one Attempt starts, one program runs, and each text arrives once. Test: `asl13_wakes_at_once_start_one_program` (`crates/rupd/src/asl_tests.rs`).

**ASL14 a failed wake leaves it asleep.** Given an asleep Agent whose resume fails or never sends `SessionStart`, when the resume's existing bound ends, then no program of that try is left, the Agent is asleep again with its first `since`, its Messages stay pending, and the caller gets the cause. roundup does not try again by itself; the next Message, prompt or Wake click does. Test: `asl14_a_failed_wake_keeps_agent_and_messages` (`crates/rupd/src/asl_tests.rs`): a refused launch and a silent one, then a wake that works and delivers each Message once.

## What the user sees

**ASL15 the row says Asleep and for how long.** Given an asleep Agent, then its row reads `Asleep · <age>`, the age counted from `since` with `railAge`. It has no failure or finished mark, raises no alert, and is not counted as ended, unread or needing the user. An idle row that folds today folds the same way asleep. A row the user stopped, one that crashed and one that is done read as before. The App reads `ended_by`, never the label's words. Test: `asl15_an_asleep_row_reads_asleep_with_its_age` (`apps/desktop/src/rail/asl_row.test.tsx`): roles, names and counts for asleep, `user_stop`, `host_died` and `done`.

**ASL16 its output stays readable, with one bar.** Given an asleep Agent or Door, when the user selects it, then its pane shows the last output the Daemon kept, up to `LOG_BYTES` (1 MiB), read-only: it scrolls, finds and copies, and takes no input. A bar reads `Asleep — conversation kept` with a `Wake` button. The bar stands where the stopped bar does; that bar and SAC3's stopped text do not show. The bar is a labelled group, and `Wake` works by keyboard. After a Daemon restart the kept output is gone: the pane shows the existing text `No output kept from an earlier run.` with the same bar. Tests: `asl16_the_kept_output_outlives_the_program` (`crates/agents/tests/scenarios/asl.rs`), `asl16_an_asleep_pane_is_read_only_with_one_bar` (`apps/desktop/src/terminal/asl_bar.test.tsx`).

**ASL17 waking shows in place.** Given an asleep Agent on screen, when any wake starts, then the row and the button read `Waking…` where `Asleep · <age>` and `Wake` stood, the button takes no second click, and no element is added or moved. When the wake succeeds, the bar goes and the pane shows the new Terminal. When it fails, both return to asleep and the cause shows in the pane's existing failure line. Test: `asl17_waking_shows_in_place_and_returns_on_failure` (`apps/desktop/src/terminal/asl_bar.test.tsx`).

**ASL18 the whole path, end to end.** Given a Daemon with a fake `claude` and a paused clock, a Door that spawned a Job and called `agent_wake` on it, when the Job works past 30 minutes, then the Door is asleep and the Job is not; when the Job reports, then the Door wakes in the same conversation and gets the wake's Message once; when 10 more minutes pass, then the Job is asleep with no process left, and the Rail has the same two rows. Test: `asl18_a_door_sleeps_through_a_job_and_wakes_on_its_report` (`crates/rupd/src/asl_tests.rs`).

## What a sleep keeps and what it loses

| Kept | Lost |
|---|---|
| row, name, order, parent, Workstream, Home | the program's memory and its children |
| Worktree and its files | a shell or server in a Terminal the Agent owns, such as a dev server: that Terminal closes (ISE8838e) |
| conversation id and saved conversation | the program's drawn screen; ASL16 keeps its text |
| Open Job record, Todos, Waits, wake requests | 1 MiB of kept output, on a Daemon restart or at the next wake |
| pending Messages | keys typed into the asleep pane |

P11: ASL2 (b) and (c) keep an open question and unsent text from being lost, because roundup cannot rebuild either. An open background task keeps the Agent awake (ASL2 a); a server in an owned Terminal does not.

## Contract plan

One PR changes the type, its generated files, `GLOSSARY.md` and every caller (rule 4).

| Where | Change |
|---|---|
| `crates/contracts/src/agent.rs`, `EndedBy` | rename `Idle` to `Asleep`, wire value `asleep`, with `#[serde(alias = "idle")]` for stored rows (ASL6); delete `IDLE_END_LABEL` |
| `crates/contracts/src/agent/rail_node.rs`, `DoorFacts` | add optional `kept_terminal`: the ended Terminal whose output an asleep Agent still shows; absent once awake, removed or after a Daemon restart |
| `StatusEvent`, `Kind` | no new field or value |
| `agent.resume` | same method and parameters; ASL10 changes what an asleep Agent's resume types |
| `packages/contracts/generated/` | regenerate; never edit by hand |
| `GLOSSARY.md` | End cause lists `asleep` for `idle`; add **Asleep** (user label `Asleep`); Resume gets the user label `Wake` for an asleep Agent; Wake request keeps its name and meaning |

`terminal_id` stays null because its readers take a value as a live program (Check 8). `kept_terminal` leaves them correct. No Kind is added because each reader of `done` or `idle` would need a third answer, and an asleep Agent is at rest in all of them.

These readers change with the type:

- `crates/agents/src`: `agent/run.rs`, `ending.rs`, `jobs.rs`, `dispatch.rs`, `resume.rs`, `clear.rs`, `rail_view.rs`, `rail.rs`, `rail/row.rs`
- `crates/messages/src`: `send.rs`, `delivery.rs`
- `crates/rupd/src`: `wake.rs`, `ask_holds.rs`, `settlement.rs`, `start.rs`, `resume.rs`, `lib.rs`
- `apps/desktop/src`: `rail/RailRow.tsx`, `rail/copy.ts`, `switcher/SearchRow.tsx`

## App plan

No App seam command and no Token is added.

| Where | Change |
|---|---|
| `state/doorNode.ts` | one `isAsleep(node)`, from `ended_by`; the row, search, Door text and bars all call it |
| `rail/doorState.ts` | `doorStateOf` returns null for an asleep Door |
| `rail/RailRow.tsx` | `Asleep · <age>` and `Waking…` replace `idleEnd` |
| `terminal/Pane.tsx` | shows `terminal_id`, else `kept_terminal`, through the existing `terminal.snapshot` and `terminal.catchUp` |
| `terminal/AsleepBar.tsx` (new) | text and one `BusyButton` that calls the existing resume command; styled by `stopped-bar` |
| `terminal/StoppedBar.tsx` | not shown for an asleep Agent |
| `rail/copy.ts`, `terminal/copy.ts` | `Asleep`, `Asleep — conversation kept`, `Wake`, `Waking…`; delete `endedByIdleness` |

## Reuse check

Each PR that adds a file or a mechanism writes its own `Reuse:` section and checks these candidates' releases again.

| Need | Pick, already here | Candidates to compare | Why not |
|---|---|---|---|
| four quiet times | the 15 s pass and `IdleWatch` | [`tokio-util` `DelayQueue`](https://docs.rs/tokio-util/latest/tokio_util/time/delay_queue/struct.DelayQueue.html) (0.7.19 in `Cargo.lock`); [`moka`](https://github.com/moka-rs/moka) per-entry expiry (0.12.16, 2026-08-09) | both fire on a time set earlier; the last key typed and the unsent text change with no event, so each firing would run the same pass, and `moka` adds a dependency |
| kept output | the Terminal's own `LOG_BYTES` ring | [`@xterm/addon-serialize`](https://github.com/xtermjs/xterm.js/tree/master/addons/addon-serialize) (installed); [`vt100`](https://docs.rs/vt100/0.16.2/vt100/) (0.16.2 in `Cargo.lock`) | the first saves a copy in the App, which U8896a forbids; the second keeps a drawn screen, a second copy of bytes the ring holds |
| button, age, bar | `BusyButton`, `railAge`, the `stopped-bar` style | `@ui-sdk/solid` (installed) | `BusyButton` already covers the busy label; no new control is needed |

## Order of work

`hand/sleep-prereqs` merges first: it stores and shows the End cause after a restart, lets the wake clock and Messages match that cause, words the slept line, and closes owned Terminals when a program exits. Each Issue below is blocked by the one above it. The times come last, so no Door sleeps before the App can show it and wake it.

| # | Key and title | Scenarios | Size, about |
|---|---|---|---|
| 1 | `asleep-end-cause`: asleep is an End cause, not a finish | ASL5, ASL6, ASL16 (Daemon test) | 900 lines: contract and all callers |
| 2 | `asleep-wakes`: a Message, prompt, wake request or click wakes it once | ASL4, ASL7–ASL10, ASL11 (Daemon test), ASL12–ASL14 | 800 lines: `crates/agents`, `messages`, `rupd` |
| 3 | `asleep-view`: the App shows an asleep Agent and wakes it | ASL11 and ASL16 (App tests), ASL15, ASL17 | 500 lines: `apps/desktop/src` |
| 4 | `asleep-times`: every quiet Claude Code Agent sleeps at its own time | ASL1–ASL3, ASL18 | 500 lines: `crates/agents`, `crates/rupd` |

Until 4 merges only reported Jobs sleep, as today, so 1 to 3 use a reported Job on the real path and a test-only end for a Door or Consult.

Overlap: `hand/sleep-prereqs` edits `resume.rs`, `rail_view.rs`, `rail/row.rs`, `dispatch.rs`, `ending.rs`, `events.rs`, `send.rs` and `wake.rs`, which 1 and 2 edit again. PR #13265 (open on 2026-12-31) edits `crates/agents/src/door.rs` and `owners.rs`; only 1's restart path could meet it in `owners.rs`, so 1 starts from a `main` that holds it.

## Not

- No sleep of an Agent that needs the user, however long it waits.
- No earlier sleep when memory is short.
- No sleep of `agy`, `opencode` or `codex` until a probe on test Agents shows each resumes and says when it is ready.
- No wake by typing, by selecting a row, or at a restart.
- No setting for the times.
- No copy of the output on disk.
- No cleanup of programs whose Agent is gone; the orphan fix does that.
