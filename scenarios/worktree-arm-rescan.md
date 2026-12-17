# A Worktree hold catches a change made while its watch arms

Module: `crates/agents/src/worktree_hold.rs`. Ids: WA10647a. Work order: [#10647](https://github.com/saadshahd/roundup/issues/10647). Terms: Daemon, Worktree (`GLOSSARY.md`). Principles: P17 (G1, G3).

A Worktree hold registers its root with the change stream, and the stream arms the watch asynchronously. A file changed after the hold's first read and before the watch is armed produces no event, so the hold must read again once the watch is armed.

## Checks on main

1. `crates/agents/src/worktree_hold.rs`, `watch_worktree`: registers the Worktree root with `Scope::Tree`; a change event marks the path or a rescan.
2. `scenarios/worktree-fold.md` WF8928a: a changed path folds that path only; this scenario adds no read when nothing changed.

## Acceptance

**WA10647a A change made while the root watch arms is marked once it is armed.** Given a Worktree hold whose root watch is registered but not yet armed, when a tracked file changes after the hold's first read and before the watch arms, then the hold marks a rescan for that Worktree as the watch arms, and the folded state shows the change without another event or the 30 s repair pass. Given no file changes in that window, then the arm marks the Worktree for one rescan at most and starts no `wt`, `git` or `gh` child. Test: `wa10647a_change_before_the_root_watch_arms_is_marked`, with a fake stream whose arming is held open.

## Not

A second watcher; a timer that rereads Worktrees.

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents -E 'test(wa10647)'` | exit 0, all tests above selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
