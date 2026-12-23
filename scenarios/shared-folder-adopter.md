# An adopter ending releases the folder whether or not the Daemon restarted (SF12141a)

Module: `crates/agents` (`src/worktree/`, `src/ending.rs`). Ids: SF12141a. Work order: [#12141](https://github.com/saadshahd/roundup/issues/12141). Adds no RPC method and no public type outside `crates/agents`. Terms: Worktree, Saved work (`GLOSSARY.md`). Builds on SF12077a and SF12118a (`scenarios/shared-folder.md`).

## Checks on main

1. `scenarios/shared-folder.md`, SF12077a: a live adopter keeps the folder the creator made.
2. `crates/agents/src/ending.rs`, `spawn_release_ended`: releases an ended run's folder when no other live node records it.
3. `scenarios/agent-folders.md`, AF8717e and AF8717j: release saves unsaved work to a `refs/roundup/saved/*` ref, then removes the folder and the branch roundup made.

**SF12141a the adopter ending releases the folder after the creator's row is removed, with or without a Daemon restart.** Found by the review of PR #12122 (work order [#12141](https://github.com/saadshahd/roundup/issues/12141)). Given Agent `a` whose `agent.spawn {worktree: {branch}}` created the folder, a second Agent `b` spawned on the same branch and live, and `rail.remove {a}` answered while `b` lives, when `b` ends with no other holder, and again when the Daemon restarts after `rail.remove {a}` and `b` then ends, then in each case the folder leaves `git worktree list` and disk, the branch roundup made for `a` is gone from `git for-each-ref refs/heads`, and `git for-each-ref refs/roundup/saved` lists exactly the refs AF8717e writes for the folder: none when it held no unsaved work, one when `b` left an untracked file. A branch or folder the user made is never deleted by this. Tests: `sf12141a_the_adopter_ending_releases_the_folder_after_the_creator_row_is_removed` (no restart) and `sf12141a_the_adopter_ending_after_a_restart_releases_the_folder` (restart between `rail.remove {a}` and the end of `b`) in `crates/agents/tests/` (fake Claude, real `git`; each asserts `git worktree list`, `git for-each-ref refs/heads` and `git for-each-ref refs/roundup/saved` once `b` ended).

## Gates

Applies P5 (no work leaves with a folder unless the Base or a saved ref holds it). Contract change: none. Implementation is one work order: SF12141a (work order [#12141](https://github.com/saadshahd/roundup/issues/12141)). Rule 7 gains no number; no visual Check moves.
