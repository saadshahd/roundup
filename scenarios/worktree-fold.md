# Worktree and GitHub state fold

Module: `crates/agents` and `crates/rupd`, the Worktree state readers (`crates/agents/src/worktrunk.rs`, `crates/agents/src/worktree/reads.rs`, `crates/agents/src/worktree_hold.rs`) and the stream owner registration of `crates/agents/src/file_stream.rs`. Ids: WF8928a–WF8928h, WF8928j, WF8928k, WF8928m, GRC1–GRC4. Work order: [#8928](https://github.com/saadshahd/roundup/issues/8928). Terms: Daemon, Agent, Project, Worktree, Adopted Worktree (`GLOSSARY.md`). Principles: P17 (G1, G3).

These clauses move Worktree and GitHub state from readers that start `wt` and `git` children on a timer or a call to a fold written by the change stream (FE8927b, `scenarios/file-event-stream.md`). A read returns the folded state and starts no child. No public RPC or contract field changes except the fold's age (WF8928g). The test names below are implementation acceptance, not claims that tests exist.

## Checks on main

1. `crates/agents/src/worktrunk.rs` (`LOCAL_INTERVAL`, `FULL_INTERVAL`, `Facts`), `crates/agents/src/worktree/reads.rs` (`Reads`, its `states`), `crates/agents/src/worktree/mod.rs` (`bases`) and `crates/agents/src/worktree_hold.rs` (`kept`, `dirty`): the `wt list` lanes and the caches this work deletes; every existing test of a mark they feed keeps passing on the folded state.
2. `scenarios/perf.md`, rule 7 and `docs/perf.md`: the Daemon budgets stay.
3. `scenarios/file-event-stream.md` FE8927b and FE8927f: owners register prefixes and no watcher is created outside the stream.

**WF8928a A changed path folds that path only.** Given a Daemon with 50 Worktrees, each registered with the stream, when one file changes in each, then the fold reads 50 paths in process with `git2`, starts 0 `wt` children, and runs 0 full `git status` over a Worktree. Test: `wf8928a_one_file_in_fifty_worktrees_reads_fifty_paths` in `crates/agents/src/worktree/`, counting path reads and child starts through the fold's seams.

**WF8928b A ref move folds that branch's ahead and behind.** Given a Worktree whose branch has folded ahead/behind counts, when the stream delivers a change under `.git/refs` or `HEAD` for that branch, then only that branch's counts are recomputed, and every other branch's counts and every path's status stay as folded. Test: `wf8928b_ref_move_refolds_one_branch`.

**WF8928c Git2 status equals `git status --porcelain -z`.** Given a fixture repository holding a rename, an untracked file, a submodule and a conflict, when the fold reads status with `git2`, then its entries (path, index state, working state) equal those `git status --porcelain -z` prints for the same repository. Test: `wf8928c_git2_status_equals_porcelain_z_on_rename_untracked_submodule_conflict`, which runs the real `git` (policy: the only test of this scenario that starts a child).

**WF8928d A read starts nothing.** Given a folded Worktree, when `agent.worktreeState`, `rail.tree` or any Rail mark reads it, then no `wt`, `git`, `gh` or `ps` child starts and no file is read; the reply comes from the fold. Given nothing changes for ten minutes with 10 idle Agents, then the Daemon starts 0 such children. Tests: `wf8928d_reads_start_no_child` and `wf8928d_ten_minute_soak_spawns_nothing` (paused time, counting `BusyKind::Spawn`).

**WF8928e `agent.worktreeState` costs the same at any Worktree count.** Given 1 and then 49 Worktrees, when `agent.worktreeState` is read for one Agent, then it counts the same reads and allocates the same bytes. Test: `wf8928e_worktree_state_cost_is_flat_in_worktree_count`, counting reads and bytes through the fold's seam.

**WF8928f Worktrees other tools made are not read.** Given a Project whose `git worktree list` holds Worktrees roundup made, Adopted Worktrees and others made by other tools, when the fold starts and when files in an other-tool Worktree change, then it registers no prefix for, reads and shows nothing of the others. An Adopted Worktree is read as a roundup one. Test: `wf8928f_other_tool_worktrees_are_never_read`.

**WF8928g GitHub state asks conditionally, only when it can change, and shows its age.** Given a Worktree's branch, when a check is running or auto-merge is armed, or right after a push or an Agent's `gh` command, then the fold asks `gh` with an `If-None-Match` ETag and a `304` keeps the folded state; at any other time it asks nothing. While GRC2's wait runs it sends no ask, and after the wait it asks once more for each read refused or held back. Each fold of GitHub state carries the time it was read, and a mark built on it shows that age wherever it is older than its last ask; on the Rail the read's age is in the PR mark's tooltip (RRT3). Tests: `wf8928g_asks_only_while_a_check_runs_or_auto_merge_is_armed`, `wf8928g_push_and_agent_gh_command_trigger_one_ask`, `wf8928g_not_modified_keeps_state_and_age_moves` and `wf8928g_folded_state_shows_its_age`.

**WF8928h A landing, a removal and Changes run their own git at once.** Given the user lands, removes or opens Changes for a Worktree, when the action starts, then its own git calls run at that moment and wait for no fold; the fold afterwards equals what they wrote. Test: `wf8928h_user_actions_run_git_without_waiting_for_the_fold`; the existing landing, removal and Changes tests keep passing. Idle CPU of the Daemon with 10 idle Agents is under 1% of a core, measured as process CPU-time deltas over 30 minutes for every roundup process and the children it starts, never `ps` %CPU or `rup busy` alone (policy: measured on the user's Mac and recorded on #8928). After a commit, a push and a check ending the Rail marks update as fast as today (policy: the existing Rail observers stay green).

**WF8928j Folds run three at a time.** Given three folds running, whatever the number of Worktrees, when a fourth Worktree's first read arrives, then its fold opens only once one of the three ends; a fold whose caller stops waiting keeps its place until it ends, so no more than three fold threads ever run. Test: `ln11662c_three_folds_run_at_once_over_the_lane`.

**WF8928k Reads during a first read wait for it.** Given a Worktree the Daemon has not read yet, when four `agent.worktreeState` reads of it arrive together, then one fold opens, the other three wait for it and answer the state it kept. Live case, 2026-12-19: 51 Agent Worktrees, each first read starting its own full fold, filled tokio's 512 blocking threads, held `rupd` at 500–1000% CPU and starved Terminal input. Test: `wf8928k_reads_during_a_first_read_open_no_second_fold` (`crates/agents/src/worktree_hold_tests.rs`, counting fold opens).

**WF8928m A failed first read is shared by the reads that waited.** Given a Worktree the Daemon has not read yet and `git2` cannot read, when four `agent.worktreeState` reads of it arrive together and the first fold ends in an error, then one fold opens, the other three wait for it and answer that same error, and none opens a fold of its own; a read that arrives after the failure has ended opens a new fold (the failure is not kept). WF8928j and WF8928k hold unchanged. Test: `wf8928m_a_failed_first_read_opens_no_second_fold_for_the_waiters` (`crates/agents/src/worktree_hold_tests.rs`, counting fold opens).

**GRC1 A refusal is told apart from other failures.** Given a Worktree with a kept PR, when GitHub answers a read with HTTP 429, or HTTP 403 with `Retry-After`, `X-RateLimit-Remaining: 0` or a body naming a rate limit, then `agent.worktreeState` carries `github_refusing` beside the kept PR and CI, both marked stale; a Worktree with no kept PR carries none; the next answer from GitHub, a `304` included, clears it. A 403 without those signs stays a failed read and starts no wait. Tests: `grc1_a_refusal_keeps_the_pr_and_an_answer_clears_it`, `grc1_a_missing_permission_is_no_refusal_and_starts_no_wait` and `grc1_a_refused_first_read_shows_no_pr`.

**GRC2 One growing wait covers every reader.** Given a refusal, when the Daemon would read a Worktree or a watched PR, then it sends no call until the wait ends: `Retry-After` seconds, else until `X-RateLimit-Reset` when `X-RateLimit-Remaining` is 0, else 2 minutes, then 4, 8 and 15, and 15 from then on. A push or an Agent's `gh` command does not cut it short. When it ends one read goes out alone; a refusal starts the next wait, another failure waits 2 minutes, and an answer ends the refusals, after which each read refused or held back runs once, one after another. Tests: `grc2_the_wait_is_retry_after_then_the_reset_then_a_growing_one`, `grc2_refusals_until_minute_41_take_five_test_reads`, `grc2_one_read_tests_alone_and_another_failure_waits_two_minutes`, `grc2_reads_already_out_do_not_lengthen_the_wait`, `grc2_each_read_held_back_runs_once_github_answers` and `grc2_the_pr_watch_holds_its_reads_until_the_shared_wait_ends`.

**GRC3 The log says it once.** Given refusals start and later end, then the Daemon's log has one line holding `GitHub is refusing calls` and the time of the next try, and one line saying GitHub answers again; neither names an account or holds `gh` output. Test: `grc3_one_log_line_starts_the_refusals_and_one_ends_them`.

**GRC4 The PR mark says GitHub is refusing calls.** Given a kept PR whose read is stale while `github_refusing` is set, then the PR mark's tooltip ends with `GitHub is refusing calls`, after the read's age, and its accessible name holds the same words before `opens in browser`; at any other time neither holds them. The mark's icon, colour, place and size and the row's text stay as RRT3 has them. Test: `grc4_the_pr_mark_says_github_is_refusing_only_while_its_read_is_old`.

## Not

Slowing a landing, a removal or Changes; showing stale state without its age.

## Verification

Policy: fold tests use a fake stream backend and fake child seam; only WF8928c starts `git`, and only WF8928h's CPU figure needs a real Daemon. Focused command:

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents -E 'test(wf8928)'` | exit 0, elapsed < 300 s, all tests above selected | command, exit code, failed test or missing selection |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `python3 loop/orders.py check <issue-body-file>` | exit 0 before editing the Issue | command, exit code, invalid field |
