# rup errors name the shape they wanted (I12024a–I12024e)

Module: `crates/rup` (`src/cli.rs`, `src/cli/help.rs`, `src/mcp/agent_tools.rs`). Ids: I12024a–I12024e. Work order: [#12024](https://github.com/saadshahd/roundup/issues/12024), from reproduced calls on 2026-12-22. Refines I2, I3 and I4 (`scenarios/cli.md`); adds no RPC, contract type or domain term. Related: SOK1 (`scenarios/spawn-order-kind.md`) owns `agent spawn --order`.

## Checks on main

1. `scenarios/cli.md`, **I4**: bad usage exits 2, the Daemon refusing exits 1.
2. `scenarios/cli.md`, **I2**: an unknown command prints `rup: unknown command` and the closest match on stderr, exit 2.
3. `crates/rup/tests/cli.rs`, `i3_json_prints_the_result_alone`: `--json` leaves stdout as the result alone.

## Scenarios

Policy: exit codes, stdout, command names and RPC wire fields do not change; only stderr text and help change. Amends I3's "`--json` leaves errors on stderr as text": under `--json` an error is one JSON line on stderr, `{"error":{"message":"…","code":"<code name>","hint":"…"}}`, where `code` is the Daemon's code name for a refusal and `USAGE` for bad usage, and `hint` is the line I3 prints next (the accepted shape for bad usage). Without `--json`, I3's two text lines stay as they are. Stdout stays empty on every error.

**I12024a extra ids say how many a command takes.** Given `rup agent stop 1 2`, when the parser rejects the second id, then stderr says `agent stop takes one id` and shows its usage line, nothing on stdout, exit 2. Given `rup agent digest 1 2` or `rup agent digest 1`, then stderr says `agent digest takes no ids; it covers the Door's own children` and shows its usage line, exit 2. The same holds for every command whose schema has fewer positionals than given: the error names the command, how many it takes (`no ids`, `one id`, or the count) and the usage line, not clap's `unexpected argument '2' found` alone. Test: `i12024a_an_extra_id_names_how_many_the_command_takes` (stop with two ids, digest with one).

**I12024b `agent check-report` help shows a verdict.** Given `rup agent check-report --help` or `rup help agent check-report`, then the help's one example passes `--verdicts` a JSON array holding one verdict, `[{"fact":1,"kind":"held"}]`, and states that `fact` is a number and `kind` is one of the values the `agent_check_report` tool lists; exit 0, stderr empty. A missing `--verdicts` (`rup agent check-report 646 --json`) is exit 2 whose message names `--verdicts` and shows the same example. Tests: `i12024b_check_report_help_and_missing_verdicts_show_a_verdict_example` (the example in help is accepted by the parser when passed back to the command against a Daemon double).

**I12024c a verdicts value that is not JSON shows the shape.** Given `rup agent check-report 646 --verdicts x`, when it is not JSON, then stderr keeps the parser's reason (`expected value at line 1 column 1`) and adds `expected a JSON array like [{"fact":1,"kind":"held"}]`, exit 2, nothing sent to the Daemon. Valid JSON of the wrong shape (an object, or an entry without `fact`) is exit 2 with the same shape line. The same applies to every object or array flag whose JSON fails to parse: the error shows the field's shape from its schema. Test: `i12024c_a_bad_verdicts_value_shows_the_expected_shape` (`x`, `{}`, `[{"kind":"held"}]`; asserts no request reached the Daemon).

**I12024d `--json` errors are JSON.** Given any error exit (1 or 2) with `--json` anywhere in the arguments, when `rup` prints the error, then stderr is exactly one line of JSON in the shape above, stdout is empty, and the exit code is the one I4 gives. This covers a clap usage error, a Daemon refusal, no Daemon (`code` `NO_DAEMON`, `hint` the socket path) and an unknown command. Without `--json` the text of I2 and I3 is unchanged. Tests: `i12024d_json_errors_are_one_json_line_on_stderr` (usage error exit 2, Daemon refusal exit 1, no Daemon exit 1, unknown command exit 2; each parses as JSON with `error.message`, and the same calls without `--json` print the old text).

**I12024e an unknown command says where the thing is.** Given `rup terminal list`, then the error is `rup: unknown command "terminal list"`, then `Terminals are listed by "rup rail tree": each Agent's node holds its terminal_id` (the hint names the real listing command), exit 2, and under `--json` it is I12024d's JSON line with that hint. No `terminal list` command is added (I1 keeps the list equal to the tool list). Test: `i12024e_unknown_terminal_list_names_the_command_that_lists_terminals`.
