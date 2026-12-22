# Effects after the guard: follow-ups

Module: `crates/agents` (`src/worktree_wiring.rs`, `src/permission_advice.rs`, `src/events.rs`, `src/removal.rs`). Ids: AE11804a–AE11804d. Work order: [#11804](https://github.com/saadshahd/roundup/issues/11804). Terms: Daemon, Rail, Agent, Extension (`GLOSSARY.md`). Principles: P9 (a read takes no turn behind a write).

Review of the work in `scenarios/effects-after-guard.md` (AE11666a–AE11666d) found four cases it does not name. No public RPC or contract changes. The test names below are implementation acceptance, not claims that tests already exist.

## Checks on main

1. `crates/agents/src/worktree_wiring.rs`, `reconcile_closed`: propagates the `unfinished_closed()` error with `?`.
2. `crates/agents/src/permission_advice.rs`, `advise_permission` and `permission_allowed`: the advice entry and its answer.
3. `crates/agents/src/events.rs`, `apply_with` and `perform`: the effects of one Signal.
4. `crates/agents/src/removal.rs`, `remove_workstream_with`: the removal and its git work.
5. `scenarios/effects-after-guard.md`, AE11666a–AE11666d, which these refine.
6. `PRINCIPLES.md`, P9.

**AE11804a a closed-worktree read error is never swallowed.** Given `import_conversation` reconciling a closed worktree whose Rail read of unfinished closed preparations fails, when it reconciles, then it returns that error exactly as `reconcile_closed` does today and the import does not proceed. Test: `ae11804a_reconcile_closed_read_error_stops_the_import`, in `crates/agents/src/worktree_wiring.rs` tests, with a Rail double whose read fails.

**AE11804b a failed effect never leaves a dead advice entry.** Given a Signal whose effects run `save_input_started` and then the permission advice ask, and the save failing so the batch stops before the ask, when a PermissionRequest for the same tool and input arrives, then the Daemon asks again and answers from that ask; no entry answers false from a closed channel. A dropped advice job removes its entry. Test: `ae11804b_failed_effect_drops_its_advice_entry`, in `crates/agents/src/events/` tests, with a save hook that fails once.

**AE11804c advice never holds the effect turn.** Given an advice job whose Extensions `toggles()` is held on a gate, when another Agent's Signal runs its effects, then those effects and its hook reply finish within 50 ms. The job reads `decider.mode()` outside the global effect turn. Test: `ae11804c_slow_toggles_do_not_stall_other_agents_effects`, in `crates/agents/src/events/` tests, with a gated toggles double and a timed second Signal.

**AE11804d a removal's git work never holds the tree.** Given a removal that succeeds with `git worktree remove` held for 500 ms, when `agent.tree` is asked, then it replies within 50 ms and the removal still ends with the same result and Rail. The success path runs `undo.remove` after the `rail` and `runs` guards drop, as the failure path restores do. Test: `ae11804d_agent_tree_answers_while_removal_succeeds_slowly`, in `crates/agents/src/removal/tests.rs`, with a git double that sleeps.

## Verification

Policy: in-memory fixtures and delay hooks, no child process, PTY, browser or real vendor. Builds on the code of `scenarios/effects-after-guard.md`; merges after it.

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents --lib -E 'test(ae11804)'` | exit 0, all four ids selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
