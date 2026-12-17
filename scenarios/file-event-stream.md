# File-event stream

Module: `crates/agents` and `crates/rupd`, one new stream module owning the Daemon's file watching. Ids: FE8927a–FE8927f, FE8927h. Work order: [#8927](https://github.com/saadshahd/roundup/issues/8927). Terms: Daemon, Agent, Project, Worktree, Adopted Worktree (`GLOSSARY.md`). Principles: P10 (idle cost).

These clauses move file watching from one `notify` watcher per owner to one stream per Daemon. Owner behaviour is unchanged: git, overview and transcript state keep their own readers and move onto the stream in #8928 and #8929. No public RPC or contract changes. The test names below are implementation acceptance, not claims that tests exist.

## Checks on main

1. `crates/agents/src/events.rs`, `crates/agents/src/worktree_hold.rs`, `crates/agents/src/spare.rs`, `crates/rupd/src/config.rs`, `crates/rupd/src/extensions/mod.rs` and `crates/rupd/src/observers.rs`: the six per-owner `notify::` watchers this work deletes; each owner's existing tests keep passing on events the stream delivers.
2. `scenarios/perf.md`, rule 7 and `docs/perf.md`: the Daemon budgets stay.

**FE8927a One stream per Daemon covers every watched folder.** Given a Daemon with a Project root, its Worktrees (the data folder's included, since a new one lives outside the Project folder) and the shared `.git`, Adopted Worktrees and 40 Agents each with a transcript folder, when the stream is running, then exactly one `notify` watcher exists for the Daemon and the Daemon's thread count at 1, 10 and 40 Agents differs by at most 2. Tests: `fe8927a_stream_opens_one_watcher_for_all_owners` (counts watchers created through the stream's backend seam while 40 owners register prefixes) in the stream module; `fe8927a_daemon_threads_flat_from_1_to_10_to_40_agents` samples thread count of a running Daemon at each size (policy: the real FSEvents thread count is observed on the user's Mac and recorded on #8927).

**FE8927b A path-prefix table routes each event to one owner.** Given owners that registered prefixes and received handles, when one file changes in each of 50 Worktrees, then the router delivers 50 events, each to exactly one owner, and no owner receives or reads another owner's path. The longest registered prefix wins; a path under no prefix is dropped. Dropping a handle removes its prefix and opens no watcher. Tests: `fe8927b_fifty_worktrees_fifty_events_one_owner_each` and `fe8927b_longest_prefix_wins_and_dropped_handle_goes_quiet`, in the stream module, on a fake backend (no real watcher).

**FE8927c The ignore filter drops build noise before routing.** Given events under `target/`, `node_modules/` or `.git/objects`, when the stream receives them, then no owner receives any, and the Daemon is not woken: the filter runs in the backend callback before the channel send. A burst of 10,000 events under `target/` from one Worktree delivers 0 events to owners and 0 wakeups. Events under `.git/` outside `objects` (HEAD, refs, index) are still delivered. Test: `fe8927c_target_node_modules_git_objects_never_wake_owners_or_daemon`, counting channel sends and owner deliveries.

**FE8927d A restart resumes from the stored event id.** Given a stream that stored its last event id, when the Daemon restarts, then the stream starts from that id, no directory is crawled, and events since the id are delivered to their owners. Where no id is stored (first run, or the OS reports the id unusable) the stream starts from now and says so in the log; it crawls nothing either way. Tests: `fe8927d_restart_resumes_from_stored_event_id_without_crawl` (the backend records its start id and a crawl counter that stays 0) and `fe8927d_unusable_id_starts_from_now`.

**FE8927e A rescan flag re-reads one folder.** Given the stream reports "rescan this folder" for a folder, when it routes that event, then only the owner of that folder's prefix receives a rescan for that folder; every other owner receives nothing and no other folder is read. Test: `fe8927e_rescan_reaches_only_the_folders_owner`.

**FE8927f No watcher exists outside the stream.** Given the source tree, when the lint test scans `crates/`, then no file outside the stream module creates a `notify::` watcher, and the six sites of Check 1 no longer do; a failure names the path. With 10 idle Agents over 30 minutes, the Daemon and the children it starts stay under 0.1% of one core, the herdr-core holder and launcher are measured and recorded beside it with no bar of their own, and all of them together stay under 1% of one core, measured as process CPU-time deltas over elapsed time, never `ps` %CPU or `rup busy` alone (decided by the owner on 2026-12-09, #9260; policy: measured on the user's Mac and recorded on #8927, since no Linux observer sees FSEvents). Test: `fe8927f_no_notify_watcher_outside_the_stream_module`, a source scan.

**FE8927h Registering and dropping a handle return at once and the owner is told when its watch is armed.** Given an owner registers a prefix while the OS is slow to arm the watch, when `register` is called, then it returns without waiting for the OS, and once the watch is armed the owner receives one rescan of its prefix, since the path may have changed before the watch existed. Dropping a handle waits for the OS no more than registering does, and an owner whose handle was dropped receives no rescan. Test: `fe8927h_an_owner_is_told_to_rescan_once_its_watch_is_armed`, on a fake backend whose watch blocks until released (policy: the request-path hang of SW10496a, where a spawn's digest waited on a watch of up to 10 s).

## Not

Changing what any owner shows; watching folders outside the Project root, Adopted Worktrees and Agent transcripts.

## Verification

Policy: stream tests use a fake backend at the stream's seam, no real watcher, child process or clock beyond a channel; only FE8927a's thread count and FE8927f's idle CPU need a real Daemon. Focused command:

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents -E 'test(fe8927)'` | exit 0, elapsed < 300 s, all tests above selected | command, exit code, failed test or missing selection |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `python3 loop/orders.py check <issue-body-file>` | exit 0 before editing the Issue | command, exit code, invalid field |
