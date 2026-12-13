# A second resume never brings back old saved work (AF8798)

Module: `crates/agents` (`src/worktree/saved.rs`). Id: AF8798. Work order: [#8798](https://github.com/saadshahd/roundup/issues/8798). Terms: Worktree, Base, Saved work (`GLOSSARY.md`). Follows AF8717b, AF8717c and AF8717e (`scenarios/agent-folders.md`).

**AF8798 a restored or empty save leaves no saved ref.** Given an ended Agent with uncommitted work whose folder was released and the work saved (AF8717e), when the user resumes it, then the folder comes back from `refs/roundup/saved/<id>` as AF8717e says and, once it exists, neither `refs/roundup/saved/<id>` nor `refs/roundup/saved-index/<id>` exists. Given the Agent then commits that work, the work reaches the Base and the Agent ends clean, when its folder is released and the user resumes again, then the folder is a fresh one from the Base, with no old commit and no old edit, staged or unstaged. Given a ref left by an earlier save and an Agent with no work off its Base, when `save_work` runs, then it deletes both refs and returns that nothing was saved. Tests: `af8798_resume_deletes_the_saved_refs`, `af8798_a_second_resume_makes_a_fresh_folder` and `af8798_an_empty_save_deletes_stale_refs` in `crates/agents/src/worktree/saved.rs`, with a real `git` in a temporary repository.

## Gates and observers

Policy: P5 holds: a ref is deleted only after the folder it rebuilt exists, so no work is lost, and a ref whose work reached the Base holds nothing. P11 holds: a failed restore leaves the ref in place. The App seam gains no command and `packages/contracts/` no type.

Checks retained on main:

| Check | Existing holder on main | Required observation |
| --- | --- | --- |
| 1 | `scenarios/agent-folders.md`, **AF8717c**, **AF8717e** | Undo and resume still return the same files from saved work. |
