# Effects after the guard

Module: `crates/agents` (`src/events.rs`, `src/agent/fold.rs`, `src/registration.rs`, `src/owners.rs`, `src/removal.rs`, `src/import_work/publication.rs`, `src/worktree_wiring.rs`). Ids: AE11666a–AE11666d. Work order: [#11666](https://github.com/saadshahd/roundup/issues/11666). Terms: Daemon, Rail, Agent, Extension (`GLOSSARY.md`). Principles: P9 (a read takes no turn behind a write).

Today the Rail and runs locks stay held while the Daemon writes the owner file, reads a transcript title, asks Extensions for permission advice, and runs git for a removal; a concurrent `agent.tree` waits for all of it. These clauses move that work after the guards drop. No public RPC or contract changes. The test names below are implementation acceptance, not claims that tests already exist.

## Checks on main

1. `crates/agents/src/agent/fold.rs`, `decide` and `Effect`: the pure fold that already returns the ordered effect list.
2. `crates/agents/src/events.rs`, `apply_with` and `perform`: today's in-lock effects.
3. `crates/agents/src/registration.rs`, `finish_starting`, `finish_resuming` and `promote_resuming`; `crates/agents/src/permission_advice.rs`, `advise_permission`.
4. `crates/agents/src/owners.rs`, `update_owner` and `save_current_owner`.
5. `scenarios/hot-method-locks.md`, HM8660a–HM8660c: the 100 ms reply bound for hot reads that this refines for `agent.tree`.
6. `PRINCIPLES.md`, P9.

**AE11666a a reply never waits for the owner-file write.** Given a Signal whose fold writes the owner file, and that write delayed by 500 ms, when `agent.tree` is asked while the Signal is applied, then it replies within 50 ms with the Rail an idle Daemon gives. `apply_with` and `perform` return the owner-file write, the transcript title read, the permission advice ask and the bus emits as effects; the caller runs them after the `rail` and `runs` guards drop. Test: `ae11666a_agent_tree_answers_while_the_owner_file_is_written`, in `crates/agents/src/events.rs` tests, with a write hook that sleeps 500 ms and a timed concurrent `agent.tree`.

**AE11666b starting and resuming never hold a guard across advice.** Given `finish_starting`, `finish_resuming` and `promote_resuming` each draining a Signal that asks for permission advice, with the Extensions ask held on a gate, when `agent.tree` is asked, then it replies within 50 ms. Each of the three returns its effects and the caller runs them after the guards drop. Test: `ae11666b_agent_tree_answers_while_advice_is_asked`, table-driven over the three in `registration.rs` tests.

**AE11666c a removal's git restore never blocks a reply.** Given a removal whose git restore is held for 500 ms, when `agent.tree` is asked, then it replies within 50 ms at the speed an idle Daemon does, and the removal still ends with the same result and Rail. The same holds for `reconcile_closed` called from `publication.rs`. Test: `ae11666c_agent_tree_answers_while_removal_git_runs`, in `crates/agents/src/removal/tests.rs`, with a git double that sleeps.

**AE11666d a moved effect is safe to redo.** Given a crash after the reply and before a moved effect finishes, when the Rail starts again, then the owner file, title and closed-worktree state match what an uninterrupted run leaves: a stale owner file is rewritten at start, never read as current, and no moved effect runs twice with a different result. Order of effects within one Signal stays `decide`'s list order, and a failed effect stops the rest. Tests: `ae11666d_owner_file_left_stale_is_repaired_at_start` and `ae11666d_effect_order_survives_any_command_order`, the second a `proptest` over random command orders asserting the final state equals the in-lock fold's. Policy: the PR body lists each moved effect and why it is safe to redo from the Rail at start (independent review traces each).

## Verification

Policy: in-memory fixtures and delay hooks, no child process, PTY, browser or real vendor. Mergeable alone under today's mutexes; the toggles snapshot is another work order.

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents --lib -E 'test(ae11666)'` | exit 0, all four ids selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
