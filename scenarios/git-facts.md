# Git facts survive a restart (GF11663)

Module: `crates/agents` (`src/worktree/fold.rs`, `src/worktree_hold.rs`, the rusqlite store of `crates/agents`). Ids: GF11663a–GF11663d. Work order: [#11663](https://github.com/saadshahd/roundup/issues/11663). Terms: Daemon, Worktree (`GLOSSARY.md`). Principles: P17. Rule 7 holds. Extends WF8928 (`scenarios/worktree-fold.md`).

After every Daemon start the fold recomputes a patch id for every commit, and moving one unrelated remote ref recounts all kept Worktrees. A patch id, an `integrated` answer and a diff shape depend only on object ids, so the Daemon keeps them in one table, `git_facts(kind, a, b, value)`, in its existing rusqlite store, capped by row count. The key holds the object ids a fact depends on, never a ref name. The in-memory `patch_ids` of `Commits` and the recount in `worktree_hold.rs` are removed. Considered and rejected: salsa (it tracks in-memory dependencies these facts do not have) and gix (it replaces git2, a rebuild).

## Checks on main

1. `crates/agents/src/worktree/fold.rs` (`Commits`, `integrated`, `Reads.patches`) and `crates/agents/src/worktree_hold.rs` (`mark_ref`): the caches and the recount this work replaces; every existing WF8928 test keeps passing.
2. `scenarios/perf.md`, rule 7: the Daemon budgets stay.

**GF11663a A restart reads no patch id again.** Given a Daemon that folded a Project's Worktrees and was stopped, when it starts and folds with every ref unchanged, then `Reads.patches` is 0 and the folded state equals the first fold's. Test: `gf11663a_a_fold_after_restart_reads_no_patch_id`, folding a fixture repository twice through two stores opened on the same file.

**GF11663b An unrelated ref move recounts nothing.** Given 41 kept Worktrees folded, when `refs/remotes/origin/x`, a ref no Worktree's branch or Base names, moves, then the fold computes 0 patch ids, 0 `integrated` answers and 0 diff shapes, and every Worktree's state is unchanged. Test: `gf11663b_an_unrelated_remote_ref_move_computes_no_fact`, counting reads through the fold's seam.

**GF11663c A fact's key holds every object id it depends on.** Given a branch and a target, when `integrated(tip, target)` is kept for one pair of commit ids and either id changes (the target gains a commit, the branch is rebased onto a new target, the branch gains a commit), then the answer is computed again for the new pair, and a rebased branch whose patches are in the target answers integrated while the same branch before the target gained them answers not integrated. The same pair after a restart is read from the table. Tests: `gf11663c_a_changed_tip_or_target_id_is_a_new_fact` and `gf11663c_a_rebased_branch_is_integrated_only_once_its_patches_are_in_target`, with a key built from commit ids only (a fact written for a ref name is never read).

**GF11663d The table is capped by row count.** Given the table at its cap, when a new fact is written, then the oldest-used rows are removed so the table holds at most the cap, and a removed fact is computed again on its next read with the same value. Test: `gf11663d_the_table_stays_at_its_cap_and_a_dropped_fact_is_recomputed`.

## Not

A key with a ref name; a fact kept for a commit the repository no longer holds beyond the cap; a second store file.

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents -E 'test(gf11663)'` | exit 0, GF11663a–d selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
