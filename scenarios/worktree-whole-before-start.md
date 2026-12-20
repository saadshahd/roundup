# An Agent never starts on a half-made Worktree

Module: crates/agents; HW11347.

Acceptance for [#11347](https://github.com/saadshahd/roundup/issues/11347). Under load (`add` took 22 s), two new Agents' Worktrees came up half made: an empty index, a 0-byte `index.lock` nobody held, `locked` still `initializing`, and 2317 tracked files missing on disk, so `git status` showed 7130 staged deletes and a `git commit -a` would have deleted the repo. The Agents started anyway.

**HW11347 a spawn starts the Agent only in a whole Worktree.** Given `agent.spawn` with a worktree (G1, G2) whose `git worktree add` returns success, when the spawn checks the folder before the exec, then the Agent starts only if the folder's index exists, no `index.lock` is held in its git dir, git's `locked` file is absent, and every file of the plan's commit is on disk. Otherwise the spawn fails with `worktree_failed` and G2b's rollback runs: no row, folder, branch `roundup/agent-<id>` or `refs/roundup/provisioning/<id>/…` ref is left, and no Agent process of the spawn ran. A folder that fails the check but holds a file the commit lacks or changed is kept, as G2b says. A whole Worktree starts as before, with no added Git call that outlasts SW10496b's bound. Tests, in `crates/agents/tests/scenarios/worktrees/provisioning.rs`, over a `git` wrapper whose `worktree add` exits 0 after leaving the half-made state:

| Case | Then | Test |
|---|---|---|
| `add` exits 0 with no index, a 0-byte `index.lock` and `locked` reading `initializing` | the spawn fails with `worktree_failed`; no row, folder, branch, ref or exec | `hw11347_a_worktree_with_no_index_after_add_fails_the_spawn` |
| `add` exits 0 with an index but tracked files missing on disk | the spawn fails with `worktree_failed` and rolls back as above | `hw11347_a_worktree_missing_tracked_files_after_add_fails_the_spawn` |
| `add` exits 0 with a whole checkout | the Agent starts in the folder | `hw11347_a_whole_worktree_still_starts_the_agent` |
