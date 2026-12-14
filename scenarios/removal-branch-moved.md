# A removal whose branch moved after the save restores the folder (RB10138a)

Module: `crates/agents` (`src/worktree/removal.rs`). Ids: RB10138a. Work order: [#10138](https://github.com/saadshahd/roundup/issues/10138). Terms: Agent, Worktree (`GLOSSARY.md`). Extends RM9142d (`scenarios/removal-failure-cause.md`) and AF8717j (`scenarios/agent-folders.md`). Tests use a real `git` in a temporary repository; no network, no model, no display.

Policy: the folder holds work the save did not see only until the delete; a delete that fails must leave the folder where the user had it, so nothing the folder gained after the save is lost.

**RB10138a a delete that fails after git dropped the registration restores the folder.** Given an Agent's Worktree folder whose branch tip moves between the save and the delete, when `remove_aside_tracked` drops the registration with `git worktree remove` and the branch delete then fails, then the call returns the delete's error, the folder is back at its path with the files it gained after the save, and the branch and its commits stay. Test: `rb10138a_a_moved_branch_tip_restores_the_folder` in `crates/agents/src/worktree/` (real `git` in a temporary repository, under 5 s: save, move the branch tip, remove; the error comes back and the post-save file is at the folder's path).

Checks retained on main:

| Check | Existing holder on main | Required observation |
| --- | --- | --- |
| 1 | `scenarios/removal-failure-cause.md`, **RM9142d** | A folder is renamed aside before git drops its record; a failed drop renames it back. |
| 2 | `scenarios/agent-folders.md`, **AF8717b**, **AF8717j** | A failed save deletes nothing; whatever branch the folder is on, the removal finishes. |
