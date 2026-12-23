# An errored child that never finished a turn does not hold a settle (SE)

Module: `crates/messages` (`digest/state.rs`), `crates/rupd` (`settlement.rs`). Ids: SE12064a. Work order: [#12064](https://github.com/saadshahd/roundup/issues/12064). Terms: Door, Workstream, Agent, Status, Rail, Terminal (`GLOSSARY.md`). Refines SC12023a (`scenarios/settle-spawned-child.md`). Adds no RPC method, Message kind or public type.

## Checks on main

1. `crates/messages/src/digest/state.rs`, `DigestNode::is_busy`: only `working`, `blocked` and `needs-you` count as busy; an `error` child is not busy.
2. `crates/messages/src/digest/state.rs`, `DigestNode::is_end`: an `error` child whose terminal is gone is at an end; one whose terminal is still open is not.

**SE12064a an errored child with an open terminal is at rest, not unsettled, even if it never finished a turn.** Found by the review of PR #12047, whose scenario SC12023a did not name this case. Given a Door that spawned a child whose first turn errors while its terminal stays open (`is_end` is false, no turn has finished), and its other children have finished, when the quiet period of DCL6 passes, then the `[settled]` note is sent once and it is not held for as long as the errored child stays on the Rail; a child that is `starting`, `idle` after a lapse, or not yet on the Rail still holds the settle as SC12023a says. Test: `se12064a_an_errored_child_with_an_open_terminal_does_not_hold_the_settle` (`crates/messages/src/digest/tests.rs`, digest only, no Daemon, no sleep; the child's Status is `error` with a terminal id and `finished` is `0`).

## Gates

Applies P6 (a Workstream holds its work). No App surface changes, so no visual Check applies.
