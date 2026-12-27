# A Spool item in hand at two Daemon deaths is set aside (IH11660)

Module: `crates/rpc` (`src/spool.rs`), `crates/rupd` (`src/drain.rs`). Ids: IH11660a–IH11660d. Work order: #11660; lands before the App's ping-and-kill Issue, which would otherwise turn a bad item into a restart loop. Adds no contract, RPC method or Token.

## Checks on main

1. `crates/rupd/src/drain.rs`, `drain_agent`: applies an Agent's items in order and removes each one after its handler answers; an item whose handler never returns holds its Agent's worker and is picked up again by the next Daemon.
2. `crates/rpc/src/spool.rs`, `pending_of` and `remove`: the queue is one file per item, read by name only.
3. `scenarios/spool-removed-agent.md`, heading **A8535b any other refusal still keeps the line**: a refused item stays and is retried; this order sets aside only an item that outlived two Daemons.

**IH11660a an item is marked in hand before its handler runs.** Given a queued item `a1:7` and a handler that never returns, when the Daemon starts applying it, then the Spool folder records that `a1:7` is in hand, before the handler is called, in a file that outlives the Daemon (not a power loss, A8473q); an item whose handler answers is unmarked when it is removed, and the mark costs no read or write of any other item (A8686b). Tests: `ih11660a_an_item_is_in_hand_on_disk_before_its_handler_runs` (`crates/rpc/tests`).

**IH11660b an item in hand at two Daemon deaths is set aside.** Given `a1:7` was in hand when one Daemon died and is in hand again when the next one dies, when a third Daemon starts, then `a1:7` moves to the Spool's set-aside folder with its bytes unchanged, the Daemon logs one `warn` line naming the item and its Agent, the Agent's row carries a `needs-you` note saying the Agent may be waiting (a set-aside `PermissionRequest` leaves it waiting) and that the file can be replayed by hand, and the Daemon serves calls without applying it. Tests: `ih11660b_an_item_in_hand_at_two_deaths_is_set_aside_and_noted` (`crates/rupd/tests`).

**IH11660c a set-aside item is never deleted, and one death alone sets nothing aside.** Given an item in hand at one Daemon death only, when the next Daemon starts, then the item is applied as before; and given a set-aside item, when any Daemon starts, expires the Spool (30 days) or drains, then the file in the set-aside folder is left as it is and no pass reads it as an owed item. Tests: `ih11660c_one_death_applies_the_item_and_a_set_aside_file_stays` (`crates/rupd/tests`).

**IH11660d a bad item does not freeze the third start.** Given a queued item whose handler never returns, when a Daemon starts and is killed, starts and is killed, and starts a third time, then the third Daemon answers a call within 2 s and the set-aside folder holds the item. Tests: `ih11660d_a_never_returning_item_is_set_aside_by_the_third_start` (`crates/rupd/tests`).

## Gates

Applies P4 (a lost item is never silent: the log line and the Agent's note name it) and P9. Risk left as it is: two SIGKILLs from an update while one good item is in hand set that item aside; it is visible and replayable.
