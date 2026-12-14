# The Daemon writes a leveled, size-capped log (S8888)

Module: `crates/rupd`, with `crates/agents`, `crates/terminal` and the other Daemon crates for the call sites. Ids: S8888a–S8888e. Work order: #8888. Adds no contract, RPC method or Token, and no change to `rup` output.

**S8888a the Daemon logs through one facade to a size-capped file.** Given a Daemon started on an isolated state folder, when it logs a `warn` line, then `rupd.log` in that folder holds the line with its level, and once the file passes the cap (1 MB) it rotates and keeps one earlier file, so the folder never holds more than twice the cap. Policy: one facade already in `Cargo.lock` (`log` or `tracing`); the file and rotation come from a maintained library, as `apps/desktop/src-tauri/src/diagnostics.rs` does for `shell.log` (`tauri_plugin_log` with `max_file_size` and `RotationStrategy::KeepOne`), with no hand-written rotation. Asserted by planned test `s8888a_warn_reaches_rupd_log_and_rotation_keeps_one_file` in `crates/rupd/tests/daemon_log.rs`.

**S8888b a handled failure is never `error`.** Given a failure the Daemon handles (a refused order, a missed read, a retry), when it logs, then the level is `warn` or `debug`; `error` marks a bug only (an invariant broken, a task that panicked). Asserted by planned test `s8888b_handled_failure_logs_below_error` in `crates/rupd/tests/daemon_log.rs`, which drives a refused order and reads the level in `rupd.log`.

**S8888c repeats of one cause collapse.** Given the same cause logged 1000 times in a row from one call site, when `rupd.log` is read, then it holds the first line and one summary line with the count, not 1000 lines. Asserted by planned test `s8888c_a_repeated_cause_logs_once_with_a_count` in `crates/rupd/tests/daemon_log.rs`.

**S8888d no content in the log.** Given an Agent turn with a prompt, a Project name and a path, when the Daemon logs any line for it, then `rupd.log` holds none of that prompt, name or path text; a line names the Agent or Project by its id. Asserted by planned test `s8888d_log_holds_ids_never_prompt_name_or_path` in `crates/rupd/tests/daemon_log.rs`.

**S8888e `eprintln!` cannot return.** Given the workspace, when `just check` runs, then `clippy::print_stderr` is denied in every crate except `crates/rup` (its output is the CLI's), no Daemon crate calls `eprintln!` outside tests, and a PR that adds one fails `lint-rust`. Asserted by planned test `s8888e_an_eprintln_in_a_daemon_crate_fails_clippy` in `loop/rules.test.sh` (a temp crate under the workspace lints). Policy: the existing 239 call sites move to the facade at the level S8888b names; `rup`'s stdout and stderr stay byte for byte.

## Checks on main

1. `scenarios/daemon-failure-line.md`, heading **S6123a the first line names the cause**: the App still reads rupd's last stderr line for a failed start, so a start refusal keeps one `eprintln!`-equivalent line on stderr in addition to the log.
2. `apps/desktop/src-tauri/src/diagnostics.rs`, function `plugin`: `shell.log` keeps its filter, size and rotation.
