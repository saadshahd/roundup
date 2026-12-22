# A Job that ends holding unpushed commits loses neither them nor its branch (JE)

Module: `crates/rupd` (`facts.rs`), `crates/agents` (`worktree/mod.rs`). Ids: JE10771a, JE10771b. Work order: [#10771](https://github.com/saadshahd/roundup/issues/10771). Adds no RPC method, Message kind or public type.

## Checks on main

1. `crates/rupd/src/facts.rs`: the `[ended] … and no report` note names the open Todos, never a commit.
2. `crates/agents/src/worktree/mod.rs`, `Worktree` provisioning: a branch checked out in any registered worktree returns `branch_checked_out`, whether or not an Agent still owns that worktree.
3. `crates/agents/src/resume.rs`, `Agents::resume_saved`: an Agent that is gone has nothing to resume (`an Agent that is gone`).

**JE10771a the ended note names the unpushed commits.** Found by a Door's report of 2026-12-18: a Job child ended "with no finding" and no report while holding a commit that was not pushed; `terminal_search` said `not found: terminal 583`, `agent_resume` said `not found: an Agent that is gone`, and the commit was found only by hand in its worktree. Given a Job child in a worktree whose branch holds commits that no remote branch holds, when it ends without a report, then (a) the `[ended]` fact sent its Door names the branch and each such commit by short id and subject, at most 5 with a count of the rest; (b) the child stays resumable by `agent_resume` (DCR2) until the user removes its worktree, so the fact never points at an Agent that is gone; (c) a Job with no such commit gets the note with no commit line, ending in SW11629c's sentence that it is resumable. Tests: `je10771a_ended_note_names_unpushed_commits` and `je10771a_job_with_no_unpushed_commit_gets_the_unchanged_note` (`crates/rupd/tests`, real Daemon, fake `claude`, a real temporary Git repository), and `je10771a_an_ended_job_with_unpushed_commits_resumes` (`crates/agents/tests/scenarios/je10771a_resume.rs`).

**JE10771b a gone Agent releases its branch.** Given a worktree whose Agent is gone (no running or saved Agent owns it) and whose branch has a commit, when `agent.spawn` names that branch, then the spawn adopts that worktree, the commit is its head, no `branch_checked_out` is returned, and nothing in it is reset or lost; a branch checked out by a live or saved Agent still returns `branch_checked_out`. Policy: this narrows check 2 only for a worktree no Agent owns. Tests: `je10771b_spawn_adopts_the_worktree_of_a_gone_agent` and `je10771b_a_branch_held_by_a_live_agent_is_still_checked_out` (`crates/agents/tests/scenarios/worktrees/provisioning.rs`, real Git, no sleep).

## Gates

Applies P4 (no work lost) and P9 (no Model turn spent finding it). This specification changes no App surface, so no visual Check applies.
