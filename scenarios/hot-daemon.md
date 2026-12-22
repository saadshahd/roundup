# Hot Daemon record

Module: `crates/rupd` (the router in `src/connection.rs`, the periodic passes `digest.rs` `push_once`, `workstream_state.rs` `tell_changes`), `crates/messages` (`delivery.rs` `spawn_push_clock`, `pushes.rs` `flush`, `failure.rs` `sweep`), `crates/rup` (`cli.rs`) and `tools/release/promote.py`. Ids: HD8493a–HD8493h. Work order: [#8493](https://github.com/saadshahd/roundup/issues/8493) (refs #8473, #5180). Terms: Daemon, Project, Message (`GLOSSARY.md`). Principles: P10 (one idle batch).

When a Project's Daemon runs hot, it records what it did and keeps a profile that can be symbolized, so a diagnosis after the hot period still names the cause. Adds one read method and one `rup` verb; new names join `GLOSSARY.md` in the implementing PR (Contract recipe). Tests use no process and no real clock: the clock, the CPU reading and the stack capture are injected.

**HD8493a a method call is counted.** Given a Daemon routing `daemon.ping` N times and another method M times, when `daemon.busy` is read, then it lists each method with its call count (N, M) and a busy time above zero, in milliseconds, summed over its calls since the Daemon started; the call to `daemon.busy` is counted as any other. Counters are atomics: a count never takes a lock the request path holds (policy: review traces the path). Test: `hd8493a_router_counts_calls_and_busy_time`, in `crates/rupd/src/tests.rs`, through the router.

**HD8493b a periodic pass is counted.** Given the passes `push_once`, `tell_changes`, `push_flush`, `sweep` (the last two are `pushes::flush` and `failure::sweep`, run by `spawn_push_clock`), when one runs, then `daemon.busy` lists that pass with its count raised by one and its busy time raised by the pass's elapsed ms, and a pass that does not run adds nothing. Test: `hd8493b_each_pass_adds_one_to_its_count`, driving each production pass once under a paused clock. Audit (policy, independent review): the PR lists every periodic loop in `crates/rupd` and `crates/messages` (each `interval`, `sleep` and `sleep_until` loop outside tests) and the counter covering it, and a loop with none is counted or named as one that does no work between wakes. The counters read from every Project's Daemon alike: `rup` shows the Daemon of the Project it acts in, and nothing is kept per Project by the App.

**HD8493c `rup` prints the counters, busiest first.** Given `daemon.busy` returns counts and busy times, when `rup busy` runs, then it prints one row per method or pass, sorted by busy ms descending (ties by name; the time is wall-clock, HD8493g), with `--json` printing the same rows, and `rup api list` lists `daemon.busy` (`crates/rup/tests/i11.rs` holds the listing check). Test: `hd8493c_rup_busy_sorts_by_busy_ms`, in `crates/rup`, over an injected reply.

**HD8493d a sustained hot Daemon writes one stack sample.** Given a pure function over injected readings (CPU percent, instant, last sample instant), when CPU has stayed above 30% for 60 s, then it says sample; below 30% at any reading in the window, or under 60 s above, it says no; a sample inside 30 min of the last says no, and exactly 30 min later says sample again. On sample, rupd writes one file in the Project data dir holding the stack addresses of each thread, the load address and the build UUID, and logs one line naming the file; it calls neither `sample` nor `dtrace`. A capture that fails logs one line and writes no file, and the cool-down starts. Tests: `hd8493d_threshold_is_a_pure_function_of_readings` (window, boundary and cool-down rows) and `hd8493d_hot_window_writes_one_file_and_the_cooldown_none`, with injected clock, CPU reading and capture.

**HD8493e the sample can be symbolized later.** Given the sample file, when it is read, then its first line names the build UUID of the running Daemon, and `just promote <dev version>` writes the symbol file of each shipped Daemon, named by that UUID, outside the App bundle, so `apps/desktop` bundle size and C9b's 20,000,000-byte limit are unchanged (`strip = "symbols"` stays in `Cargo.toml`). A helper turns a sample file and its symbol file into function names with `atos`, and fails with exit 1 naming the UUID when no symbol file matches. Tests: `hd8493e_sample_file_names_the_running_build_uuid`, in `crates/rupd`; `hd8493e_promote_keeps_a_symbol_file_by_uuid` in `tools/release/promote.test.py`; `hd8493e_symbolize_fails_on_an_unknown_uuid` for the helper, with `atos` replaced by a fake.

**HD8493f the shipped symbol file holds DWARF.** Given a release folder whose `rupd.dSYM` is a symlink to a dSYM folder in `deps/` (`split-debuginfo = "packed"`), when `pack` runs, then the archive holds `rupd.dSYM/Contents/Resources/DWARF/rupd` of the folder the link points to, and the helper reads it; given a `rupd.dSYM` with no file in `Contents/Resources/DWARF/`, `pack` exits 1 naming that path and writes no archive, so `just promote` fails loud. Tests: `hd8493f_pack_archives_the_folder_a_dsym_symlink_points_to` and `hd8493f_pack_fails_naming_a_dsym_with_no_dwarf_file` in `tools/release/promote.test.py`.

## Reuse (rule 9, for the implementing PR)

Candidates named by the order: `tokio-metrics` (task poll and busy time), `tracing` with a counting layer, `pprof` or `backtrace` for the sample. The PR names two with release evidence and says which covers what, and why a rejected one lacks a capability, rule 7's cold start or RSS, or recent releases. Counters stay atomics; rule 7 holds.

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p rupd -p rup -E 'test(hd8493)'` | exit 0, all five ids selected | command, exit code, failed test or missing selection |
| `python3 tools/release/promote.test.py` | exit 0 | command, exit code, failed test |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |

**HD8493g the counters name what they measure.** Given a method that waits 120 ms and does no work, when `daemon.busy` is read, then its row's time is named `wall_ms` (wall-clock from entry to return, waits included, never CPU time), and `rup busy` heads that column `wall ms`, never "busy ms". Tests: `hd8493g_rup_busy_names_its_column_wall_ms`, in `crates/rup`; the field is read as `wall_ms` by `hd8493a_router_counts_calls_and_busy_time` and `crates/rup/tests/i11.rs`.

**HD8493h a stack sample gives its memory back.** Given a Daemon process, when one stack sample starts, reports and ends, then it allocates under 16 MB in all and holds under 8 MB of it afterwards. Test: `hd8493h_a_stack_sample_gives_its_memory_back`, in `crates/rupd/tests/hd8493h_sample_memory.rs`, over a counting allocator.
