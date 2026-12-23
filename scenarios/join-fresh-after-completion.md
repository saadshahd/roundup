# A joined job never hands out a finished result (JN12130)

Module: `crates/agents` (`src/lane.rs`) and `scenarios/` only for this specification. Ids: JN12130a. Work order: [#12130](https://github.com/saadshahd/roundup/issues/12130) (extends LN11662a–b, found by the review of #12125). Terms: Agent, Lane (`GLOSSARY.md`). Rule 7 holds.

`lane::Join::run` joins a job whose key is running, then removes the key after the work completes. A request that arrives between the work finishing and the removal takes the finished result, which can predate a write that completed in that gap. `agent.ownedChanges` is the caller: a read still finishing when a write completes must not answer a request made after the write.

**JN12130a a request made after a job finished never takes that job's result.** Given a `Join` job under one key whose work has finished and whose first caller has not yet returned, when a second caller with the same key arrives, then the second caller's work runs (today the finished result is returned and the work is skipped); given two callers that arrive while the work is still running, then the work runs once and both get its result. Given `agent.ownedChanges` requested after a write to the Agent's Worktree completes while an earlier read for the same Agent is finishing, then the answer reflects the write. Tests: `jn12130a_a_caller_after_completion_runs_its_own_work` (`crates/agents`, red on `main`), `jn12130a_callers_during_the_run_share_one_result` (keeps LN11662a), `jn12130a_owned_changes_after_a_write_sees_the_write` (`crates/agents`).

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents -E 'test(jn12130)'` | exit 0, the tests selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
