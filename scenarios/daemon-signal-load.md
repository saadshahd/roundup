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

**DL11566b `top` runs only while `fseventsd` may be swollen.** `fseventsd` is a root process, so `proc_pid_rusage` and `proc_pidinfo` refuse the Daemon (`EPERM`, measured on macOS 26) and `sysinfo` reads 0 for it; the setuid `top` and `ps` are the readers left, and one `top` costs about 2.5 s of CPU against under 10 ms for one `ps -p`. Given `fseventsd` whose resident size and last footprint are both under 256 MB, when `FOOTPRINT_EVERY` passes twenty times, then `top` starts once and `ps -p` answers the rest; given either is 256 MB or more, then `top` starts at every period, so a swollen `fseventsd` is named as soon as before; a footprint that grew only in compressed memory is found within 10 min. Tests: `dl11566b_a_small_fseventsd_starts_one_top_in_ten_minutes`, `dl11566b_a_swollen_fseventsd_is_read_by_top_every_period` (`crates/rupd/src/load.rs`, fake readers, no process).

**DL11566c a tool call's Signal lists an unchanged Worktree once.** The start of a shell call lists the checkouts it can reach and its end lists them again (OSW1). Given an Agent's own Worktree, which the Daemon already watches for file changes, when 100 shell calls start with no file, index or Base change between them, then git lists it once, and `rev-parse`, `symbolic-ref` and `merge-base` run only for the first; given a file changes, then the next start lists it once more; given HEAD moves, then its Base is read once more. The end of a call always lists: a watch reports the call's own writes late. A checkout with no watch, or whose watch is not armed, is listed at each call, because HEAD, index and branch do not show an edit or a new file. Tests: `dl11566c_a_hundred_calls_in_a_still_watched_worktree_list_it_once`, `dl11566c_a_head_move_reads_the_base_again_once`, `dl11566c_a_checkout_nobody_watches_is_listed_at_each_call` (`crates/agents/src/worktree/reads.rs`), `dl11566c_a_watched_worktree_is_listed_once_until_its_watch_reports_a_change` (`crates/agents/src/worktree_hold_listing_tests.rs`).

**DL11566d idle Agents cost no `ps`.** Given Agents whose turns have ended and none with a background job (DCL3) or a stray (F5), when 60 s pass on a paused clock, then no `ps` child starts and the F5 scan runs no timer; given a Door's turn runs, then the scan reads each interval (DS9740a holds) and stops one interval after the turn ends. Test: `dl11566d_idle_agents_start_no_ps_in_60_s` (`crates/agents/src/door.rs`, counting `ps` at the helper, paused clock).

**DL11566e a stop returns within its own bound under load.** The spawn helper (`crates/rpc/src/busy.rs`) has no slots, so no stop queues behind polls there: a stop waits `CLEAN_EXIT_BOUND` for the clean exit and the kill's own bound after it. Tests: `a7_stop_kills_a_claude_code_that_ignores_its_exit_keys_after_the_bound` (`crates/agents/src/ending.rs`), `tk9257_kill_timeout_clears_stopping_mark` (`crates/terminal`). Observer: on the user's Mac, `rup agent stop` of a working Agent in a project of 20 active Terminals replies in under 8 s (policy; no unit test asserts it, so a missing observation is not a pass).

## Verification

Policy: tests use in-memory fixtures, a counting spawn helper and a paused clock; no real `claude`, browser or PTY. Wall times in the Issue are not asserted; counts are. The implementing PR records the post-change `rup busy` rows for the same kinds on #11566.

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p rupd -p agents -E 'test(dl11566)'` | exit 0, elapsed < 300 s, DL11566a–d selected | command, exit code, failed or missing test |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
