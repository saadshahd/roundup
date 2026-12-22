# A test leaves no process running (TP11049)

Module: `crates/rupd` (`tests/support/rupd_harness.rs`), `crates/rup` (`src/machine.rs`, `tests/a34/`), `crates/agents` (`tests/spawn/`), `crates/terminal` (the scratch core session helper), `loop/` helpers that `check.yml` and the justfile run, and `scenarios/` only for this specification. Ids: TP11049a–TP11049d. Work order: [#11049](https://github.com/saadshahd/roundup/issues/11049). Related: #10142 (the live Dev session), #9247 (harness cores), HL8977 (`scenarios/helper-lifetime.md`). Terms: Terminal, Daemon, herdr-core (`GLOSSARY.md`). Rule 7 holds.

On one Mac on 2026-12-19, 186 processes started by tests had parent PID 1, aged 1–17 days: fake `claude` and size-program scripts that loop forever, SIGWINCH draw loops, two `herdr-core --hc-launchd` servers under a scratch `HOME`, and 14 `rup relay` processes whose socket folder was gone. Each carries `NEXTEST_TEST_NAME`.

Not in scope: how the App's own Daemon keeps its core and holder across restarts (MC51); the loop machinery.

## Checks on main

1. `crates/rupd/tests/support/rupd_harness.rs`: `Drop for Rupd` and `end_core`, the one place a rupd test ends its core.
2. `crates/rup/src/machine.rs`: `relay`, the accept loops on `relay_socket()` and `live_socket()`.
3. `crates/agents/tests/`, spawn tests: the environment they pass to a Terminal (`HC_SESSION`, `HOME`).
4. `scenarios/helper-lifetime.md`, HL8977b: helpers end with their last user; this scenario covers what tests leave, not the product.

**TP11049a a test ends every process it started.** Given a test that starts a Daemon, a core or Terminals whose programs loop forever, when the test passes and when it panics, then every process it started is gone within 5 s of the test's end, the programs inside its Terminals included, and a core already gone is not started again to be stopped (the teardown never runs `server status`, which starts a core when none answers). Given a test that restarts its Daemon, or crashes it and never restarts it, then the restarted Daemon keeps the first one's scratch `HOME`, and what either left under it is gone within 5 s of the last Daemon's end or the test's end, with or without a test core. The teardown ends processes only under a `HOME` strictly inside a system temporary folder, links resolved; it refuses any other, and the account's real `HOME` always, with an error. It matches that `HOME` exactly, spares the test process and its ancestors, and after 5 s fails naming what is left. Tests: `tp11049a_a_passing_test_leaves_no_terminal_program` and `tp11049a_a_panicking_test_leaves_no_terminal_program` in `crates/rupd/tests/`, each opening a Terminal on a Python loop and, after the harness drops, finding no process whose environment holds the test's `NEXTEST_TEST_NAME`; `tp11049a_a_dead_core_is_not_restarted_by_the_teardown`, in the same place, finding no `herdr-core` after a test whose core exited first; `tp11049a_a_restarted_daemon_ends_what_the_first_one_left` and `tp11049a_a_crashed_daemon_never_restarted_leaves_no_terminal_program`; `tp11049a_the_cleanup_refuses_a_home_that_is_no_scratch_folder`, `tp11049a_the_real_home_is_known_when_a_caller_changed_home` and `tp11049a_the_cleanup_spares_the_test_its_ancestors_and_other_homes`.

**TP11049b a test in any crate uses its own core session and scratch `HOME`.** Given a test in `crates/rupd`, `crates/rup`, `crates/agents` or `crates/terminal` that starts a Terminal, when it runs with `HC_SESSION=roundup-dev` and the real `HOME` in the caller's environment, then the Terminal's core is a session named for the test run and its `HOME` is a scratch folder removed at the end, and the live Dev session gains no Terminal. A source lint test reads the test folders' text and fails with path and line on a spawn test that forwards the caller's `HC_SESSION` or `HOME`. Tests: `tp11049b_a_spawn_test_never_reaches_the_live_session` in `crates/agents/tests/`, running a spawn with the caller's `HC_SESSION` set and finding the live session's Terminal list unchanged; `tp11049b_tests_do_not_forward_the_callers_session_or_home`, a text lint under 1 s in `crates/rpc` (policy: the allowed file list is the shared scratch session helper alone).

**TP11049c `rup relay` exits when its socket is gone.** Given a running `rup relay`, when its bridge socket file or its live socket file is removed, then the process exits 0 within 2 s with no stuck accept, and removing its queue folder does the same. Given the socket files present, then it keeps running (the existing relay behaviour is unchanged). Tests: `tp11049c_relay_exits_once_its_socket_file_is_gone`, `tp11049c_relay_exits_once_its_queue_folder_is_gone` and `tp11049c_relay_keeps_running_while_its_sockets_exist` in `crates/rup/tests/`.

**TP11049d one guard fails a nextest run that leaves a process behind.** Given a nextest run, when it ends, then a guard step lists processes whose environment holds that run's `NEXTEST_RUN_ID` or the scratch `HOME` the Daemon harness names after the run (a core's holder carries no run id), kills them and fails with each one's pid, command and `NEXTEST_TEST_NAME`; a run that leaves none passes. The guard reads the process table once and runs under 2 s. It runs on every `check` Rust lane and on the `mac` profile, and changes no workflow other than `check.yml`. Tests: `tp11049d_a_leftover_process_fails_the_guard`, `tp11049d_a_core_known_only_by_its_scratch_home_fails_the_guard` and `tp11049d_a_clean_run_passes_the_guard`, in the guard's own `loop/` test beside it, with a `sleep` carrying a made-up `NEXTEST_RUN_ID` as the leftover (policy for the wiring: independent review traces the step in `check.yml`).

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p rupd -p rup -p agents -p rpc -E 'test(tp11049)'` | exit 0, every named test selected | command, exit code, failed or missing test |
| `python3 loop/leftovers.test.py` | exit 0 | command, exit code, failed case |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
