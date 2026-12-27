# A settle never fires while a spawned child has not ended its first turn (SC)

Module: `crates/rupd` (`settlement.rs`), `crates/messages` (`digest/state.rs`), `crates/agents` (`claude_code/starting.rs`). Ids: SC12023a–SC12023d. Work order: [#12023](https://github.com/saadshahd/roundup/issues/12023). Terms: Door, Workstream, Agent, Status, Rail (`GLOSSARY.md`). Refines SW11629a (`scenarios/settle-working-children.md`) and DCL6 (`scenarios/door-closed-loop.md`). Adds no RPC method, Message kind or public type.

## Checks on main

1. `crates/rupd/src/settlement.rs`, `settle_doors`: a Door is skipped while `door_has_busy_child` holds, and the `[settled]` note is sent from the stored digest, not from a fresh read.
2. `crates/messages/src/digest/state.rs`, `DigestNode::is_busy`: only `working`, `blocked` and `needs-you` count as busy; an `idle` child is at rest (SW11629 Check 1: a starting Agent that lapses to `idle` before its first Signal does not hold a settle).

**SC12023a a spawned child is not at rest from its spawn until its first turn ends.** Found by a Door's report (#12023): a Door received `[settled] Every Agent in this Workstream is at rest` and a request to call `workstream_clear_finished` while a child it had just spawned was working; the digest delivered with the note read `working, starting`. Given a Door that spawned a child (`agent_spawn`) whose first turn has not ended, whatever the child's row Status reads at that moment (`starting`, `idle` after a lapse, or not yet on the Rail), when the quiet period of DCL6 passes, then no `[settled]` note and no `[stopped]` note is sent, nothing is cleared, and the first settle after the child's first turn ends follows DCL6 and SCL11244 as they stand. Amends SW11629a, which holds only while the Status reads `starting`. Test: `sc12023a_a_spawned_child_holds_the_settle_until_its_first_turn_ends` (`crates/rupd/src/settlement_tests.rs`, real Daemon, fake `claude`, fake clock, no sleep; the child's Status is `idle` after a lapse before its first Signal).

**SC12023b the `[settled]` note is sent only if a fresh read of every child still says at rest.** Given a Workstream whose stored digest reads every child at rest, when a child starts or works between that read and the send, then the note is not sent, and a later settle sends it once the child is at rest; a child that is at rest on the fresh read does not delay the note. Test: `sc12023b_a_child_that_starts_before_the_send_holds_the_note` (`crates/rupd/src/settlement_tests.rs`, real Daemon, fake `claude`, no sleep; the child is spawned after the quiet period ends and before the send).

**SC12023c a child whose first prompt is undelivered does not hold the settle.** Given a child whose first prompt passed its bound without a receipt (U7946b, told to its parent by `[undelivered]`) and that has not started a turn, when the quiet period of DCL6 passes, then the child no longer counts as unsettled under SC12023a: its siblings' ends are told as DCL6 and AB4 say, and a Job among such children is named by the `[stopped]` note. A turn that starts late holds the settle again while it runs. Tests: `sc12023c_a_child_whose_first_prompt_is_undelivered_does_not_hold_the_settle` (`crates/messages/src/digest/sc12023_tests.rs`), `sc12023c_an_undelivered_child_does_not_hide_its_siblings_end` (`crates/rupd/src/settlement_tests.rs`).

**SC12023d a Message no receiver can take does not hold the settle.** Given a Message pending to a child that has ended, or to a child SC12023c names, when the quiet period of DCL6 passes, then that Message stays pending for the child and the Door is told of the other children as DCL6 says. A Message pending to any other child still holds the settle. Test: `sc12023d_a_message_to_an_ended_child_does_not_hide_its_siblings_end` (`crates/rupd/src/settlement_tests.rs`).

## Gates

Applies P6 (a Workstream holds its work). No App surface changes, so no visual Check applies.
