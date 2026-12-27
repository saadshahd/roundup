# An update keeps every running Door, Mode and resumed Agent (UKR)

Module: `crates/agents` (owner records, reattach, start, resume). Ids: UKR1–UKR4, UKR6. Work order: #7722. Narrows A12a and S5981a; amends #7717's outside-process case for roundup's own surviving program. Adds no RPC method and no public type.

## Checks on main

1. `crates/agents/src/owners.rs`, `Agents::reattach`: reattaches only an Agent node whose record holds the node's current Attempt, then drops the record.
2. `crates/agents/src/spawn.rs`, `save_owner` call: only a launch writes an owner record; the resume attach in `crates/agents/src/registration.rs` writes none.
3. `crates/agents/src/resume.rs`: a start that adopts a live program waits for an acknowledgement and stops the program when none comes.
4. `crates/agents/tests/scenarios/fork_open.rs`: calls `reattach_owners()` in-process.

**UKR1 every Terminal attach saves the owner record.** Given an Agent, Door or Mode that starts, or resumes an earlier conversation, when its Terminal attaches, then the owner record holds that node's id, Run, Attempt and conversation, so a node resumed any number of times has one record naming its current Attempt. Test: `ukr1_a_resumed_door_and_a_resumed_agent_save_their_owner_record` (`crates/agents/tests/scenarios/fork_open.rs`).

**UKR2 a reopen reattaches Doors, Modes and resumed Agents.** Given a Door, a Mode resumed once and an Agent resumed once, each running under an owner (A12a), when `reattach_owners` runs on a reopened Project, then each keeps its Terminal, Attempt and conversation, reports running, and nothing new launches: launch count unchanged, no input typed, no Model turn spent (P9). A record whose owner is gone, exited or replaced is dropped as A12a says. Test: `ukr2_reopen_reattaches_a_door_and_a_resumed_agent_on_the_same_terminal_and_attempt` (`fork_open.rs`).

**UKR3 a start never stops a live program of its node.** Given the reopen of UKR2, when `agent.resume` or a Door start runs for a node whose program is live, then it attaches that program as the node's current run with no acknowledgement wait (LP8753a, `scenarios/core-restart.md`); it never stops the program, and the pid is the same afterwards. This holds for roundup's own surviving program and wins over #7717 for it; a Claude Code background-service conversation outside roundup keeps #7717's case. Test: `ukr3_a_start_after_reopen_leaves_the_live_program_alive` (`fork_open.rs`, one case each for a Door and a resumed Agent).

**UKR4 a reattach keeps the Channel state.** Given a reattached Agent whose Channel read connected before the exit, when the reopen completes and the Channel deadline passes with no new event, then the Channel still reads connected and no deadline was re-armed by the reattach; a Channel that read missing stays missing. Test: `ukr4_reattach_keeps_the_channel_state_and_arms_no_deadline` (`fork_open.rs`).

**UKR4a a Channel nobody recorded still settles.** Given an Agent whose Channel read neither connected nor missing in the owner record when the Daemon stopped, whatever its Status read, when the Daemon reopens and the Channel deadline passes with no new event, then the Channel reads missing, and the Messages that waited for it are written at the next eligible time. Test: `ukr4a_a_channel_unread_at_the_exit_settles_after_the_reattach` (`fork_open.rs`).

**UKR7 a first order carried by the launch is matched after a reopen.** Given a Codex, OpenCode or agy Agent, whose first order travels in its program's own start, when the Daemon is killed after the program started and before its first hook, then the reopened Project still waits for that hook: the first one makes the order `submitted`, so the Agent's Report is taken, and the Door is not told that the Agent never started. A hook whose receipt the store could not take does not use it up: the next hook makes the order `submitted`. An order whose receipt was already read stays as it is. Test: `ukr7_a_first_order_in_the_launch_is_matched_after_a_reopen` (`fork_open.rs`).

**UKR6 a running Terminal names its own inbox.** Given an Agent whose Terminal started and whose Daemon was killed before the owner record was written, or halfway through it, when the Project opens again, then the Agent is reattached with the inbox its program was launched with, read from the Terminal's own labels, and a Message sent to it is written there. An owner record is replaced whole, so a killed Daemon leaves the old one or the new one. Test: `ukr6_a_terminal_with_no_owner_record_keeps_its_inbox_over_a_reopen` (`fork_open.rs`).

## Observer

Mac, only the user's Mac makes it: Restart to update with a working Door of an Auto Workstream and a Mode resumed once. Both keep their pids, the Door's turn continues, the Rail shows both running, and a new unassigned Todo reaches the Door after the update (S5981a).

## Gates

Applies P9: no reopen spends a Model turn or types input. No App surface changes, so no visual Check applies.
