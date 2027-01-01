# A removal that fails after its reply is retried by the Daemon and never returns a row (RF8741a–RF8741d)

Module: `crates/rupd` (`src/removal/deferred.rs`), `crates/agents` (`src/removal.rs`), `crates/contracts` (RF8741a's event) and `apps/desktop/src/rail/menu/`. Ids: RF8741a–RF8741d. Work order: [#8741](https://github.com/saadshahd/roundup/issues/8741). Terms: Agent, Worktree (`GLOSSARY.md`). Completes IA8643d's last sentence as RSR1a amends it (`scenarios/instant-actions.md`) under AF8717g's wording (`scenarios/agent-folders.md`) and U5991c (`scenarios/rail-instant-actions.md`). Found by the review of PR #8740.

Policy: a stop, save or delete a removal runs after its reply (IA8643d) may fail. Each Agent of a selection ends on its own: one Agent's failure never undoes another's finished stop and delete. A failed step never returns a row (RSR1a); the Daemon retries it and sends a failure event naming the operation, the failed Agent ids and one line of text, a contract change by the Contract recipe whose names join `GLOSSARY.md`. The text follows AF8717g: no folder, git or branch word.

**RF8741a–RF8741c retired in part:** superseded by RSR1a (`scenarios/removal-stays-removed.md`): a failed step after the reply no longer returns a row; it is retried and the row stays gone. The failure line's wording (AF8717g) and Retry's absence of a second action hold.

**RF8741a retired: a failed background step no longer returns the row.** RSR1a holds in its place: given an Agent whose removal was answered and whose save or delete then fails, `rail.tree` still omits the Agent and its children, the Daemon keeps and retries the step, and it sends one failure line per operation in AF8717g's words with the cause in RM9142a's details line. Tests: `rf8741a_a_failed_background_step_returns_the_row_and_sends_the_failure` and `rf8741a_the_returned_row_shows_the_failure_line_once` go; their halves that check the failure event and the line shown once move into RSR1a's tests.

**RF8741b retired: one Agent's failure never returns a row, and never undoes another's finish.** Given a selection of three Agents, two finished and one whose delete fails, then all three stay off the Rail; the two finished stay stopped and deleted, the failed one's unfinished step is retried (RSR1a), and the Undo of the operation brings back all three as AF8717c says. Test: `rf8741b_a_failed_agent_returns_alone` goes; RSR1a's `rsr1a_a_save_that_always_fails_keeps_the_folder_and_the_row_gone` holds the selection case.

**RF8741c retired: no returned row offers Retry.** The Daemon retries the unfinished step itself (RSR1a); the App shows no Retry action and sends no second removal call for a failed Agent. RC9601b's "RF8741c's Retry" reads as the Daemon's own retry. Tests: `rf8741c_retry_removes_only_the_failed_agent_again` goes.

**RF8741d no live clause restores a row after a failed step.** Policy: a reader building from this file alone builds no returned row, no Retry action and no second removal call; every clause that once said so is retired above, and RSR1a is the only clause that orders what follows a failed step. Judged by review against RSR1a.

## Gates and observers

Policy: P11 (an action never leaves a half state) holds because a removed Agent stays gone and its unfinished step is retried (RSR1a); P3 holds because the failure shows its text (U5991c).

Checks retained on main:

| Check | Existing holder on main | Required observation |
| --- | --- | --- |
| 1 | `scenarios/instant-actions.md`, **IA8643d**, **IA8643e** | The reply still comes before the stop and the delete; ten removals still finish together. |
| 2 | `scenarios/agent-folders.md`, **AF8717b**, **AF8717c** | A failed save deletes nothing; Undo returns the same files. |
| 3 | `scenarios/rail-instant-actions.md`, **U5991a**, **U5991c** | A failed call shows its text. |
