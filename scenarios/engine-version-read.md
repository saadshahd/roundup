# The engine version check ends within 5 s when a wrapper leaves a program holding its output (EV12447a to EV12447c)

Module: `crates/agents` (`src/launch_files.rs`, `src/claude_code/launch/`, `src/opencode/launch.rs`) and `scenarios/` only for this specification. Ids: EV12447a, EV12447b, EV12447c. Work order: [#12447](https://github.com/saadshahd/roundup/issues/12447). Terms: Agent (`GLOSSARY.md`). Rule 7 holds.

Before it starts an Agent, roundup runs `<engine> --version` for `claude` and `opencode`. `version_output` waits at most 5 s for the command to exit, then reads its output with no limit; a wrapper script that leaves a background program holding stdout makes that read end only when the program does, and `agent.spawn` never returns (seen in `rwe1`, PR #12353). Which versions an engine supports and what a version unlocks are out of scope.

**EV12447a a version check that is held open ends within 5 s as unknown.** Given an engine whose `--version` prints a version, exits, and leaves a child holding its stdout open, when an Agent is started with it, then the check returns within the 5 s the exit wait already allows (the exit wait and the read share one 5 s limit, not 5 s each), the version counts as unknown exactly as a failed check does today (the start proceeds with the behavior for an unknown version), and the left-behind program is neither waited for nor required to exit. Test: `ev12447a_a_child_holding_stdout_ends_the_check_within_5s_as_unknown`, which starts a stand-in script `claude` that runs `sleep 30 &` and exits, and fails without the fix by running past its bound.

**EV12447b both engine starts share the limit.** Given the stand-in of EV12447a as `claude` and as `opencode`, when an Agent of each engine starts, then each start returns within the limit and proceeds as for an unknown version. Both starts call the one `version_output`, so no start has its own unlimited read (policy). Tests: `ev12447a_a_child_holding_stdout_ends_the_check_within_5s_as_unknown`, `ev12447b_an_opencode_start_with_a_lingering_wrapper_returns`.

**EV12447c a well-behaved engine reads as before, and no other short command reads without a limit.** Given an engine that prints its version and exits with its output closed, then the version is read in full as today. Given every place in `crates/` that runs a short command, limits its exit and then reads its output, then each reads under the same kind of limit or from a file. The survey on `origin/main` found none besides `version_output`: `crates/agents/src/pr_checks.rs` (`run`, a reader thread joined after the process group is killed), `crates/agents/src/worktree/command.rs` and `worktree/remote_main.rs` (output to temporary files), `crates/agents/src/model_listing.rs` (`run_read`) and `crates/agents/src/limits.rs` (reader threads with `recv_timeout`) and `crates/rupd/src/evidence.rs` (`curl` with its own time limit); the PR names any more it finds. Test: `ev12447c_a_wrapper_that_exits_cleanly_reports_its_version`.

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents -E 'test(ev12447)'` | exit 0, the tests named above selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
