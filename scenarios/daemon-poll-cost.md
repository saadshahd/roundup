# The Daemon's polls start one process table read and one landed read (DS9740)

Module: `crates/agents` (`src/scan.rs`, `src/claude_code/background.rs`, `src/events.rs`, `src/resume/ack_timeout.rs`, `src/worktree/landed.rs`, `src/changes_reads.rs`) and `scenarios/` only for this specification. Ids: DS9740a–DS9740d. Work order: [#9740](https://github.com/saadshahd/roundup/issues/9740) (follows CS8908a, CS8908c). Terms: Daemon, Agent, Busy counters (`GLOSSARY.md`). Rule 7 holds.

The owner asked why input lags in some projects. On the Stable Daemon, 23–37 min after start, `ps -ax -ww` ran 442 times (32 s CPU in 23 min) from the 2 s background poll per watched Agent, `agent.ownedChanges` ran 286 calls of about 870 ms each (a `git rev-parse` and a `git hash-object` per file), and RSS grew from 134 MB to 317 MB. Not in scope: the git that `agent.signal` ran under the `runs` and `rail` locks (#9739).

## Checks on main

1. `crates/agents/src/claude_code/background.rs`, `read_table` and `POLL_MS`; `crates/agents/src/scan.rs`, `read_table`: each starts its own `ps` through `rpc::busy`.
2. `crates/agents/src/events.rs` and `crates/agents/src/resume/ack_timeout.rs`: the other readers of a process table.
3. `crates/agents/src/worktree/landed.rs`: the `hash-object` run per file; `scenarios/daemon-child-processes.md`, CS8908a: the `spawn` rows count each child.

**DS9740a one `ps` snapshot serves every reader.** Given N Agents watched by the scan poll (`SCAN_INTERVAL`, 10 s for Agent and Door stray scans) and the readers of `background.rs`, `events.rs`, `resume/ack_timeout.rs` and `scan.rs`, when one poll interval passes, then at most one `ps` child starts, whatever N; a reader that needs a table at most as old as its own request takes the snapshot already held when it is that new, else reads one. On macOS, reading through `libproc` and `sysinfo` (`ps_table` in-process pass) starts zero `ps` children, and meets this clause. Tests: `ds9740a_ten_watched_agents_start_one_ps_per_poll`, `ds9740a_a_second_reader_inside_the_age_bound_starts_no_ps`, `apple_ps_table_spawns_no_ps_and_parses_for_callers` (Apple-only), in `crates/agents`, counting `spawn` rows of the `ps` kind (and `ps_table` pass rows on Apple) at the helper over a paused clock.

**DS9740b a stale snapshot is never served past its bound.** Given a held snapshot older than the age bound (policy: at most `POLL_MS`), when any reader asks, then it reads a new one and a failed read is returned to that reader as today (`Error::ProcessTableUnreadable`, the ack-timeout `conflict`), never the old table. Test: `ds9740b_a_snapshot_older_than_the_bound_is_read_again`, in `crates/agents`.

**DS9740c `agent.ownedChanges` reads each file's landed state once per HEAD or index change.** Given an Agent's owned files and a Worktree whose HEAD and index have not changed, when `agent.ownedChanges` is called twice, then the second call starts no `git rev-parse` and no `git hash-object`; given HEAD moves or the index changes, then each file is read again once, and a file edited since is marked from the new read, never the old one. Tests: `ds9740c_a_second_call_over_an_unchanged_head_starts_no_git`, `ds9740c_a_head_move_reads_each_file_once_more`, `ds9740c_an_edited_file_is_not_marked_from_the_old_read`, in `crates/agents`, counting `spawn` rows of the `git` kind at the helper.

**DS9740d RSS holds the rule 7 bound, and a growth names its holder (observer).** Given 10 Agents, none working, when the Daemon has run 40 min, then its RSS is under 150 MB beyond its start; if it grows past that, the PR names the structure that holds the memory and bounds it with a test named `ds9740d_<holder>_is_bounded`. Observer: a Mac or Linux soak reading `ps -o rss=` at start, 10, 20, 30 and 40 min (policy; no unit test asserts it, so a missing observation is not a pass).

## Verification

Policy: tests use in-memory fixtures and the helper's counter, no real `claude`, browser or PTY.

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents -E 'test(ds9740)'` | exit 0, elapsed < 300 s, DS9740a–c selected | command, exit code, failed or missing test |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
