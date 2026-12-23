# --json errors are JSON on every rup command (I12067a)

Module: `crates/rup` (`src/cli/actions.rs`, `src/cli/data.rs`, `src/cli/ext.rs`, `src/cli/events.rs`). Ids: I12067a. Work order: [#12067](https://github.com/saadshahd/roundup/issues/12067), from the review of PR #12050. Refines I12024d (`scenarios/cli-argument-errors.md`); adds no RPC, contract type or domain term.

## Checks on main

1. `scenarios/cli-argument-errors.md`, **I12024d**: `--json` errors are one JSON line on stderr for usage errors, Daemon refusals, no Daemon and unknown commands.
2. `crates/rup/tests/cli.rs`, `i12024d_json_errors_are_one_json_line_on_stderr`.

## Scenarios

Policy: exit codes, stdout, command names and RPC wire fields do not change; only stderr under `--json` changes. Without `--json`, today's text stays as it is.

**I12067a side commands print JSON errors under `--json`.** Given any error exit (1 or 2) with `--json` anywhere in the arguments from `rup actions`, `rup data`, `rup ext` or `rup events`, when `rup` prints the error, then stderr is exactly one line of JSON `{"error":{"message":"…","code":"<code name>","hint":"…"}}` as I12024d defines it, stdout stays empty (events already printed on stdout stay), and the exit code is unchanged. This covers the App not open (`APP_CLOSED`), a FORBIDDEN refusal, an unknown action (`rup actions foo --json`, `hint` the closest match and `run "rup actions"`), a bad action argument, an unreadable Daemon or App answer, and `rup events` losing its connection (`message` `connection lost after event N`, `hint` `resume with --after N`). Tests: `i12067a_actions_json_errors_are_one_json_line` (unknown action, bad argument, App closed), `i12067a_data_and_ext_json_errors_are_one_json_line` (a Daemon refusal and a usage error from each), `i12067a_events_json_connection_loss_is_one_json_line` (resume point in `hint`); each parses as JSON with `error.message`, and the same calls without `--json` print the old text.
