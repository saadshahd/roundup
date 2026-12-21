# The Daemon under 22 active terminals (DL11566a–DL11566e)

Module: `crates/rupd` (`src/event_log.rs`, `src/load.rs`, `src/resources.rs`), `crates/agents` (`src/ending.rs`, `src/ps_table.rs`, `src/worktree/`) and `scenarios/` only for this specification. Ids: DL11566a–DL11566e. Work order: [#11566](https://github.com/saadshahd/roundup/issues/11566) (follows DS9740a–DS9740d, HM8660a–HM8660c, RE9260). Terms: Daemon, Agent, Worktree, Event, Event log (`GLOSSARY.md`). Rule 7 holds.

`rup busy` on a Daemon with about 22 active Terminals over 22 min: `agent.signal` 838 calls, 1,153.8 s wall (152.9 s CPU); the `spawn` rows `git rev-parse` 1,240 calls (436.4 s), `git ls-files` 439, `git diff` 442, `ps` 389 (174.5 s), `git symbolic-ref` 452, `git merge-base` 441 and `top mem` 17 calls at about 6 s each; `agent.resourcesChanged` was 5,571 of 10,964 Event log rows (50.8%); RSS 257 MB; `rup agent stop` took 11.7 s. Wall time far above CPU time is children and waits, not work.

## Checks on main

1. `crates/rupd/src/event_log.rs`, `d10_every_event_but_terminal_output_is_saved_and_numbered`: today every Event but Terminal output is saved and numbered; `crates/rpc/src/module.rs`, `EVENT_WINDOW`, `Bus::emit`.
2. `crates/rupd/src/load.rs`, `resources_changed` and the loop over `set_loads`; `scenarios/resources-changed.md`, RE9023 and RE9260: the push carries the Agent's id and load, and the strip reads `project.resources` on it.
3. `crates/rupd/src/load.rs`, `footprint` and `FOOTPRINT_EVERY`: one `top -l 1 -stats mem` child per 30 s.
4. `crates/agents/src/ps_table.rs` and `scenarios/daemon-poll-cost.md`, DS9740a, DS9740b: one `ps` per poll interval.
5. `crates/agents/src/ending.rs`, `CLEAN_EXIT_BOUND` and the kill that follows it; `scenarios/terminal-kill-timeout.md`, TK9257.
6. `scenarios/hot-method-locks.md`, HM8660b: `agent.signal` replies within 100 ms while a write is held.

**DL11566a `agent.resourcesChanged` is sent, never saved.** Given a Daemon whose Agents' loads move on every sample, when 1,000 `agent.resourcesChanged` Events are emitted, then each subscriber receives each one in order and the Event log gains none of them and spends none of its `EVENT_WINDOW` numbers on them, so the log's 10,000 rows hold the Events a reconnecting App replays (B44 holds for all other kinds). Given an App that reconnects after a gap, then it reads `project.resources` once on connect as today and misses no number. Tests: `dl11566a_resources_changed_is_sent_and_not_saved` (`crates/rupd/src/event_log.rs`, a fake Bus subscriber and a count of log rows), `dl11566a_other_events_are_still_saved_and_numbered` (the d10 assertion for every other kind).

**DL11566b the memory read starts no child.** Given a Daemon on macOS with one Agent working, when `FOOTPRINT_EVERY` passes ten times on a paused clock, then no `top` child starts, whatever the 30 s cadence; the footprint comes from a call into the system (`proc_pid_rusage`) or an installed crate that makes it, and the numbers `project.resources` returns match the ones `top -stats mem` gave for the same fixture process. Rule 9 holds: the PR's `Reuse:` names `sysinfo` (installed) and the other candidates. Test: `dl11566b_footprint_starts_no_top_child` (`crates/rupd/src/load.rs`, a counting spawn helper and a fake reader, no process).

**DL11566c `agent.signal` starts no git child for an unchanged Worktree.** Given an Agent whose Worktree HEAD, index and branch have not changed, when 100 `agent.signal` calls arrive in 10 s, then the `spawn` rows of the `git` kind (`rev-parse`, `ls-files`, `diff`, `symbolic-ref`, `merge-base`) number at most one per kind for the first call and zero for the other 99; given HEAD moves or the index changes, then the next call reads each once more and never serves the old read (the DS9740c rule, applied to the signal path). Tests: `dl11566c_a_hundred_signals_over_an_unchanged_worktree_start_one_git_per_kind`, `dl11566c_a_head_move_reads_git_again_once`, in `crates/agents`, counting `spawn` rows at the helper (CS8908a). The PR names, on #11566, the call that starts each of the five kinds on the signal path (policy: the Issue gives counts, not callers).

**DL11566d idle Agents cost no `ps`.** Given 22 Agents whose turns have ended and none with a background job (DCL3), when 60 s pass on a paused clock, then no `ps` child starts and the 2 s poll runs no timer; given one Agent starts a background job, then one `ps` per poll interval starts, whatever the number of Agents (DS9740a holds), and stops one interval after the job ends. Test: `dl11566d_idle_agents_start_no_ps_in_60_s` (`crates/agents/src/ps_table.rs`, counting `ps` at the helper, paused clock).

**DL11566e a stop returns within its own bound under load.** Given 20 Agents whose polls and signals hold the helper's slots, when `agent.stop` is called for one whose program ignores the clean exit, then it replies in at most `CLEAN_EXIT_BOUND` plus the kill's wait plus 1 s, counted from the call, because the stop's own child work is not queued behind the polls' (HM8660b, TK9257 hold). Test: `dl11566e_a_stop_under_poll_load_replies_within_its_bound` (`crates/agents/src/ending.rs`, paused clock, a program that ignores the stop, 20 held poll children). Observer: on the user's Mac, `rup agent stop` of a working Agent in a project of 20 active Terminals replies in under 8 s (policy; no unit test asserts it, so a missing observation is not a pass).

## Verification

Policy: tests use in-memory fixtures, a counting spawn helper and a paused clock; no real `claude`, browser or PTY. Wall times in the Issue are not asserted; counts are. The implementing PR records the post-change `rup busy` rows for the same kinds on #11566.

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p rupd -p agents -E 'test(dl11566)'` | exit 0, elapsed < 300 s, DL11566a–e selected | command, exit code, failed or missing test |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
