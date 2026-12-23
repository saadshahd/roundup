# Removal: a failed git removal after the Rail commit

Module: `crates/agents` (`src/removal.rs`, `src/removal/tests.rs`). Ids: AE12111a. Work order: [#12111](https://github.com/saadshahd/roundup/issues/12111). Terms: Daemon, Rail, Workstream, Agent (`GLOSSARY.md`). Principles: P9 (a read takes no turn behind a write).

Review of the work in `scenarios/effects-after-guard-followups.md` (AE11804d) found a case it does not name: the Rail delete commits and the following `git worktree remove` fails. No public RPC or contract changes. The test name below is implementation acceptance, not a claim that a test already exists.

## Checks on main

1. `crates/agents/src/removal.rs`, `remove_workstream_with`: the `Ok(out)` arm, `report_undo`, and `Removal::drop` with its `restore_all`.
2. `scenarios/effects-after-guard-followups.md`, AE11804d, which this refines.
3. `PRINCIPLES.md`, P9.

**AE12111a a failed git removal never restores a folder no node points at.** Given a removal whose Rail delete has committed and whose `git worktree remove` then fails (a locked or busy folder), when the removal ends, then it returns `Ok` with the Workstream and its Agents gone from the Rail, the failure is reported once as a warning, the folder is left on disk as it was, and `Removal::drop` runs no `restore_all` for it, so no Rail row, branch or folder is recreated. A removal whose git work succeeds ends as AE11804d states. Test: `ae12111a_failed_git_removal_after_rail_commit_restores_nothing`, in `crates/agents/src/removal/tests.rs`, with a git double whose `worktree remove` fails and a Rail read after the removal.

## Verification

Policy: in-memory fixtures and git doubles, no child process, PTY, browser or real vendor. Builds on the code of `scenarios/effects-after-guard-followups.md`; merges after it.

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents --lib -E 'test(ae12111a)'` | exit 0, the id selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
