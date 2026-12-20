# A Daemon restart never deletes a working child's Worktree, and names any child it could not keep (DRL11082)

Module: `crates/agents` (owner reattach, `src/removal.rs`), `crates/rupd` (startup, the restart note). Ids: DRL11082a–DRL11082b. Work order: [#11082](https://github.com/saadshahd/roundup/issues/11082). Terms: Agent, Worktree, Saved work, Daemon, Resume (`GLOSSARY.md`). Extends A5335a (`scenarios/daemon-restart-children.md`), AF8717b, AF8717c, AF8717f (`scenarios/agent-folders.md`) and WL10755b (`scenarios/worktree-loss-and-check.md`); their other clauses hold. Principles served: P5 and P11 (`PRINCIPLES.md`).

Decided (policy): the Issue's first two reports are met by SWB11068a and SWB11068b (`scenarios/spawn-base.md`, [#11068](https://github.com/saadshahd/roundup/issues/11068)): a new branch is cut from the Project's default branch or a named `base`, and a retried spawn with the same `name` and `branch` returns the first child. This file adds nothing for them.

Incident 2026-12-19: after a rupd restart three working child Agents left the Rail, their Worktrees were deleted, about 17 minutes of work was gone, no Resume was offered, and only a hook note said so.

## Checks on main

1. `crates/agents/src/owners.rs`, `Agents::reattach_owners`: a saved owner that does not reattach is dropped and its Agent reports `done` (A5335a, A12a).
2. `crates/agents/src/removal.rs`: deletes an ended Agent's folder after saving its work (AF8717b, AF8717f, WL10755b).

**DRL11082a a restart keeps a working child's row and Worktree, with its work saved and Resume offered.** Given a Door with three child Agents `working` in Worktrees with uncommitted edits, when the Daemon restarts and a child's program is not reattachable (its owner or core Terminal is gone), then the child's row stays on the Rail, its Worktree folder and branch are not deleted by the open or by the sweep (AF8717f), `refs/roundup/saved/<id>` holds its edit and new file, and its available actions (`agent.get`) hold Resume, which returns the same files (AF8717c). A child whose program reattaches is unchanged (A5335a, A5335d). Test: `drl11082a_a_restart_keeps_an_unreattachable_child_row_worktree_and_resume` in `crates/rupd/tests/`, with a real `git`, three fake children, the Daemon reopened and the sweep run; the rows, folders, saved refs and actions asserted.

**DRL11082b the restart note names every child the Daemon could not keep running.** Given DRL11082a's Daemon restart where two children reattach and one does not, when the note for the Door is written, then it lists the one by name and id with its Worktree path and that Resume is offered, and says nothing of the two kept; a restart that loses no child writes no such line. Test: `drl11082b_the_restart_note_names_each_unreattached_child` in `crates/rupd/tests/`, reading the note after the reopen of DRL11082a and asserting the name, the id, the path, that the section holds exactly one entry, and that no kept child is named by name or as an entry's leading id (an id is a short number, so it is never searched for as a substring of the note, whose Worktree paths contain digits).

## Gates

Applies P5 (no work leaves with a folder unless a saved ref holds it) and P11 (a loss is said, by name, where the user reads it). P9 holds: neither clause starts a program; only the user's Resume does (A5335b). The specification changes no App surface, so no visual Check applies. `loop/rules.sh vocab` exits 0.
