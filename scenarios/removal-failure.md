# A removal that fails after its reply says why, returns only what failed, and offers Retry (RF8741a–RF8741c)

Module: `crates/rupd` (`src/removal/deferred.rs`), `crates/agents` (`src/removal.rs`), `crates/contracts` (RF8741a's event) and `apps/desktop/src/rail/menu/`. Ids: RF8741a–RF8741c. Work order: [#8741](https://github.com/saadshahd/roundup/issues/8741). Terms: Agent, Worktree (`GLOSSARY.md`). Completes IA8643d's last sentence (`scenarios/instant-actions.md`) under AF8717g's wording (`scenarios/agent-folders.md`) and U5991c (`scenarios/rail-instant-actions.md`). Found by the review of PR #8740.

Policy: a stop, save or delete a removal runs after its reply (IA8643d) may fail. Each Agent of a selection ends on its own: one Agent's failure never undoes another's finished stop and delete. The Rail returns exactly the failed Agents, with their children, and shows the failure's text once. The one action is Retry; leaving the returned row is keeping it, so no second action exists (IA8643f is retired). The failure reaches the App as a Daemon event naming the operation, the failed Agent ids and one line of text; it is a contract change by the Contract recipe, and its names join `GLOSSARY.md`. The text follows AF8717g: no folder, git or branch word.

**RF8741a–RF8741c retired in part:** superseded by RSR1a (`scenarios/removal-stays-removed.md`): a failed step after the reply no longer returns a row; it is retried and the row stays gone. The failure line's wording (AF8717g) and Retry's absence of a second action hold.

**RF8741a a failed background step returns the row with its text.** Given an Agent whose removal was answered and whose stop, save or delete then fails (a fake seam that fails the step), when the failure happens, then `rail.tree` again lists the Agent at its place under its parent with its children, the Daemon sends the failure event for that operation with the Agent's id and one line of text, and the App shows that line once beside the returned row with a Retry action. Daemon stderr is no longer the only record. Tests: `rf8741a_a_failed_background_step_returns_the_row_and_sends_the_failure` in `crates/rupd/tests` (the tree and the event), and `rf8741a_the_returned_row_shows_the_failure_line_once` in `apps/desktop/src/rail/menu/` (the line, one Retry action, no second line on a repeated event).

**RF8741b one Agent's failure leaves the others removed.** Given a selection of three Agents, two with programs stopped and folders deleted and one whose delete fails, when the background work finishes, then only the failed Agent and its children return to the Rail; the other two stay removed, their programs stay stopped and their folders stay deleted, and the Undo of the operation brings back the two as AF8717c says. Test: `rf8741b_a_failed_agent_returns_alone` in `crates/rupd/tests` (a fake that fails one Agent's delete: `rail.tree` lists that Agent only, and the other two programs and folders are gone).

**RF8741c Retry runs the removal again for the failed Agent.** Given RF8741a's returned row, when the user chooses Retry, then the row leaves in the next frame (U5991a), the call goes out with a new `operation` id for that Agent only, and the Daemon stops, saves and deletes it as the first removal did. Given the retry fails again, then RF8741a's line shows again with Retry. Tests: `rf8741c_retry_removes_only_the_failed_agent_again` in `apps/desktop/src/rail/menu/` (the frame, the call's ids) and in `crates/rupd/tests` (a second failure returns the row and the event).

## Gates and observers

Policy: P11 (an action never leaves a half state) holds because a failed Agent returns whole and a finished one stays gone; P3 holds because the failure shows its text (U5991c).

Checks retained on main:

| Check | Existing holder on main | Required observation |
| --- | --- | --- |
| 1 | `scenarios/instant-actions.md`, **IA8643d**, **IA8643e** | The reply still comes before the stop and the delete; ten removals still finish together. |
| 2 | `scenarios/agent-folders.md`, **AF8717b**, **AF8717c** | A failed save deletes nothing; Undo returns the same files. |
| 3 | `scenarios/rail-instant-actions.md`, **U5991a**, **U5991c** | A failed call returns the row with its text. |
