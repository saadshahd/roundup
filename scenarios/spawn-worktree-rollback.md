# A spawn that rolls back tells no one it is working

Module: crates/agents; SW10496a, SW10496b.

Acceptance for [#10496](https://github.com/saadshahd/roundup/issues/10496). Under load (about 12), `rup agent spawn --worktree` failed with `worktree_failed: Git deadline exceeded` after the parent had already been pushed `[digest] <name> is working` for the Agent the spawn then rolled back. U6000e holds as written: the starting row is published before the worktree step, and a failed launch leaves no node showing `starting`.

**SW10496a a rolled-back spawn is never announced as working.** Given `agent.spawn` with a worktree whose worktree step fails (a Git deadline, or any `worktree_failed`), when the spawn rolls back its Agent from the Rail, then no `[digest] <name> is working` push reaches the parent or any Message for that Agent, before or after the rollback; a spawn that succeeds is announced as before. The digest reads a node only once its launch has passed the worktree step, and a `starting` node is never told as `working`. Tests: `sw10496a_a_failed_worktree_spawn_pushes_no_working_digest` and `sw10496a_a_successful_spawn_still_pushes_its_digest`, in `crates/agents/tests/scenarios/spawn.rs`, through the real `rupd` with a fake `claude`, a held then failed provisioning step and a parent Agent whose Messages are read; no real Git load.

**SW10496b the spawn's planning Git commands have their own budget.** Policy: this edits G2a's "Planning stays bounded". `agent.spawn` with a worktree gives each Git command of its worktree step other than `git worktree add` and `git worktree remove` the bound `SPAWN_WORKTREE_BOUND` (a new constant, 20 s) in place of the 3 s `BOUND` of the App-facing Git operations. `git worktree add` and `git worktree remove` keep G2a's stall rule and its 25 s ceiling unchanged, and the whole step stays under the App's 30 s call bound (D9), so the App's call never times out before a bound fires. A command that runs past its bound is killed and the spawn fails with `worktree_failed`; the rollback then runs G2b's removal, leaving no folder, branch, provisioning ref or row, and no Git process of the spawn running.

| Case | Then | Test |
|---|---|---|
| A planning command takes longer than `BOUND` and less than `SPAWN_WORKTREE_BOUND` | the Agent starts in its worktree and no `Git deadline exceeded` is returned | `sw10496b_a_slow_git_inside_the_spawn_bound_still_starts_the_agent` |
| A planning command passes `SPAWN_WORKTREE_BOUND` | the spawn fails with `worktree_failed`, leaves no node, folder, branch, ref or running Git process, and SW10496a holds | `sw10496b_git_past_the_spawn_bound_fails_cleanly` |
| `git worktree add` or `remove` runs on | G2a's stall rule and 25 s ceiling apply, not `SPAWN_WORKTREE_BOUND` | `g2a_a_checkout_slower_than_the_app_bound_still_starts_the_agent`, `d9_the_app_worktree_provision_wait_stays_within_the_call_bound` |

Tests: the two `sw10496b_` tests are in `crates/agents/tests/scenarios/spawn.rs`, with a Git double that sleeps on an injected clock and `Git::with_bound` for the short bound; no real load.
