# A stopped Agent says what stopped it, and a restart never ends a waiting Agent (SAC)

Module: `crates/agents` (end labels, restart), `apps/desktop/src/rail` (stopped-Door text). Ids: SAC1–SAC4. Work order: #9928. Adds no RPC method; SAC1 adds the end labels `exited by signal: ended by an App quit` and `exited by signal: ended by a Daemon restart` to the set `run.rs` writes (policy).

Source: the owner, 2026-12-13 (#9928): a Door waiting on them (needs-you) read "stopped, exited by signal" with no cause; Terminals of two Projects went `done` 6 ms apart, so one event ended both.

## Checks on main

1. `crates/agents/src/agent/run.rs`, `exit_end`: a signal no sender here named is `EndedBy::HostDied`, labelled `exited by signal: not sent by roundup`.
2. `apps/desktop/src/rail/copy.ts`, `doorStopReasons`: maps five `exited by signal: …` labels to plain reasons.
3. `apps/desktop/src/rail/doorState.ts`, `doorStateText`: with no mapped reason it prints `<name> stopped, exited by signal`.
4. `apps/desktop/src/rail/doorState.ts`, `doorStateLine`: says whether Start resumes or begins fresh.
5. `crates/agents/src/owners.rs`, `Agents::reattach`: reattaches a live program after a reopen (UKR2, `scenarios/update-keeps-runs.md`).

**SAC1 an App quit and a Daemon restart each name themselves as the cause.** Given an Agent with a live Terminal, when the Daemon stops on an App quit, an App update or a restart and the Agent's program ends by that signal, then the run's end is recorded with that cause and the Agent's label is `exited by signal: ended by an App quit` or `exited by signal: ended by a Daemon restart`, never `not sent by roundup`. Given a signal no sender of roundup's named, the label stays `not sent by roundup`. Test: `sac1_a_shutdown_names_its_cause_in_the_end_label` (`crates/agents/tests/scenarios/`), asserting both labels and the unchanged outside-signal label.

**SAC2 a restart or update never ends a waiting Agent.** Given an Agent whose Status is `needs-you` or `idle` with a live program, when the Daemon restarts or the App updates, then the program is left alive in its holder and reattached (UKR2), or, where it cannot be, its record keeps the conversation so Start resumes it; no path of the memory guard, call it a day, App quit, update or restart signals an Agent whose Status is `needs-you`. Test: `sac2_a_restart_keeps_a_waiting_agent_resumable` (`crates/agents/tests/scenarios/`), with the test-support core (MC57), asserting no signal reaches the waiting Agent's program across a restart and that its conversation id survives; and `sac2_the_guard_and_call_it_a_day_skip_a_needs_you_agent`.

**SAC3 the stopped-Door text names the cause in plain words.** Given a stopped Door whose end label is each of `stopped by you`, `ended by the memory guard`, `ended by an App quit`, `ended by a Daemon restart`, and a crash (a non-zero code or `not sent by roundup`), when its overlay shows, then the line reads `<name> stopped. You stopped it.`, `… The memory guard ended it: this Mac was low on memory.`, `… The App quit and ended it.`, `… The Daemon restarted and ended it.`, `… It crashed.`, and no line holds `exited by signal`. An asleep Door shows none of these: its pane keeps its output under the bar of ASL16 (`scenarios/asleep-agents.md`). Test: `sac3_the_stopped_door_names_the_cause_in_plain_words` (`apps/desktop/src/rail/`).

**SAC4 the overlay says what Start does and that no work is lost.** Given the stopped Door of SAC3, when its overlay shows, then below the cause it reads `Start picks up the same conversation.` when the Agent has a conversation to resume and `Start begins a new conversation.` when it has none. Test: `sac4_the_stopped_door_says_what_start_does` (`apps/desktop/src/rail/`).
