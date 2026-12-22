# A resumed Agent knows roundup's own stop, and a new Worktree starts from a fixed commit (OSW)

Module: `crates/agents` (resume, `src/worktree/`). Ids: OSW1–OSW3. Work order: [#11830](https://github.com/saadshahd/roundup/issues/11830). Extends RAQ1–RAQ2 (`scenarios/resume-after-app-quit.md`) and G2c (`scenarios/worktrees.md`). Terms: Agent, Worktree, Base, Context (`GLOSSARY.md`). The spawn result's new word is a Contract change (rule 4): `agent_spawn`'s reply and every caller change in the implementation PR.

## Checks on main

1. `scenarios/resume-after-app-quit.md`, RAQ1: only an `app_quit` end adds a line; RAQ2 says `idle` and `guard` add none. Agent 865, stopped by roundup's `guard` while it worked, read Claude Code's "[Request interrupted by user]" as the user's stop and refused to go on.
2. `crates/agents/src/worktree/fresh.rs`, `Git::base_head` and `start_commit`: a new branch starts at the Project checkout's `HEAD`, so `agent_spawn` with `worktree.branch` "hand/git-config-trim" started on top of the branch the checkout then held.
3. `crates/contracts/src/agent.rs`, `EndedBy`: `app_quit`, `daemon_restart`, `guard`, `host_died` and `idle` are ends roundup made; `user_stop` and `agent_exit` are not.

**OSW1 a resume after a stop roundup made tells the Agent the user did not interrupt it.** Given an Agent whose last end is `ended_by` `guard`, `idle` or `daemon_restart` (with `app_quit`, which RAQ1 settles), when it is resumed, then the Agent's first input carries RAQ1's one line, ahead of any `prompt`, written once per resume. A last end of `user_stop`, `agent_exit` or `host_died` adds no line, so a user's own interrupt is still honoured. Supersedes RAQ2's `idle` and `guard` (and the daemon restart it left out): RAQ2 holds for `user_stop`, `agent_exit` and `host_died`. Test: `osw1_a_resume_after_a_roundup_stop_tells_the_agent_to_go_on` (`crates/agents/tests/scenarios/`, with a fake Claude; asserts the text the program received for each of the six ends).

**OSW2 a new Worktree's start commit does not depend on the checkout's branch.** Given `worktrees` on (G1) and a Project whose checkout holds branch `a`, when `agent.spawn {worktree: {branch: "b"}}` makes a new branch `b` (no branch `b` exists locally or on `origin`), then `b` starts at the Base's tip (the default branch's commit G2c reads, else `HEAD` only when the Project has no default branch), never at a work branch the checkout happens to hold; the same call with the checkout on branch `c` starts `b` at the same commit. `from` (the `unknown_base` rule) and G2c's existing and `origin` rows hold as they are. The Project's checkout stays untouched. Test: `osw2_a_new_branch_starts_at_the_base_whatever_the_checkout_holds` (`crates/agents/src/worktree/`, a real git repository with two work branches).

**OSW3 the spawn result says whether the Worktree was created or adopted.** Given `agent.spawn {worktree: {branch}}`, when the branch has no Worktree, then the result's `worktree` says `created`; when a Worktree already holds the branch (as an Agent's folder or an adoptable one, G10), then the Agent starts in it and the result says `adopted`, with that folder's path. Test: `osw3_the_spawn_result_says_created_or_adopted` (same file as OSW2, both cases).

## Gates

Applies P9: OSW1's line rides the resume's own first input and starts no extra turn. OSW2 adds no `git fetch` (G2d) and runs no `git` command that writes in the Project's checkout. OSW3 changes no App surface, so no visual Check applies.
