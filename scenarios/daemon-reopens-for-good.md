# An open Project's Daemon that dies is started again, however long it stays down (RD13383)

Module: `apps/desktop/src-tauri` (`project_task.rs`, `reopen.rs`, `config.rs`). Ids: RD13383a–RD13383d. Work order: [#13383](https://github.com/saadshahd/roundup/issues/13383) (with #13384 and #13381). Terms: Daemon, Project, Terminal (`GLOSSARY.md`). Principles: P7, P9, P11. Adds no contract, RPC method or Token. Extends U6249b (`scenarios/failure-handling.md`): its 1, 3 and 9 s reopens and the first three clauses stand; the give-up after the third goes.

Measured 2026-12-31 to 2027-01-01: a Project's Daemon ended at 22:31Z after the laptop lid was closed and opened ("Disconnected: exited by signal", #13381), and stayed down until 08:44Z, when the user came back. The App ran all night and two other Projects' Daemons stayed up. Meanwhile an Agent's Terminal and a `rup` call every 30 minutes got "no Daemon answered" (`rail_tree`, `pad_read`).

## Checks on main

1. `apps/desktop/src-tauri/src/reopen.rs` and `config.rs`, `reopen_wait`: returns a wait for the first three failures and `None` after, so `project_task.rs` (`started`, `fail_run`) sets no `retry` and the Supervisor idles.
2. `apps/desktop/src-tauri/src/project_task.rs`, `Supervisor::started`: after the give-up it settles the open with the error and stops; nothing starts the Daemon again until the user's Reopen.
3. `scenarios/rupd-one-per-project.md`, **RL11661b**: a Daemon that stops answering is ended and reopens on U6249b's waits, which end the same way (the line RD13383d updates).

**RD13383a a Daemon that stays down is tried again every 60 s.** Given an open Project whose Daemon has exited and whose reopens at 1, 3 and 9 s have all failed, when 60 s pass, then the App starts the Daemon again, and again every 60 s after each failure, for as long as the Project is open. The "Disconnected" line stays while it fails and the Toast adds no line per try. The 1, 3 and 9 s waits and the count of three before "Disconnected" shows are unchanged. Tests: `rd13383a_a_daemon_that_stays_down_is_started_again_every_60_seconds` (`apps/desktop/src-tauri/tests/`), with controlled readiness failures and paused time, asserting waits of 1, 3, 9 s, then 60 s twice more, one start per wait, and one failure line.

**RD13383b the first start that works restores the Project with no Agent input.** Given RD13383a's Project after the fifth failed try, when a start succeeds, then the App reconnects as after any reopen: the failure clears, the Rail and events refetch, each live Terminal reattaches under its id (A5335a), and the next failure count starts at 0, so a later exit begins again at 1 s. No Agent receives input and no program starts a second time (P9). Tests: `rd13383b_a_late_reopen_restores_the_project_and_resets_the_waits` (`apps/desktop/src-tauri/tests/`), asserting `daemon-exited` with no recovery after the success, the first wait of a second exit being 1 s, and a launch count of zero on the fake Daemon.

**RD13383c closing the Project ends the tries.** Given RD13383a's Project waiting on a 60 s try, when the user closes it or quits the App, then no start follows, and no Daemon is left running after `close()` returns (RL11661c). The user's Reopen while waiting starts at once and resets the count. Tests: `rd13383c_close_cancels_the_pending_try_and_reopen_starts_at_once` (`apps/desktop/src-tauri/tests/`), asserting zero starts after close and one start at once on Reopen.

**RD13383d a Daemon ended for silence is tried again every 60 s too.** Given an open Project whose Daemon RL11661b ended with `reason: "not-responding"` and whose reopens at 1, 3 and 9 s have all failed, when 60 s pass, then the App starts the Daemon again, and again every 60 s after each failure, for as long as the Project is open, as RD13383a does for a Daemon that exited; RD13383b and RD13383c hold for it. The `Daemon not responding` line stays while it fails. Tests: `rd13383d_a_daemon_ended_for_silence_is_started_again_every_60_seconds` (`apps/desktop/src-tauri/tests/`), with the fake Daemon ended by RL11661b's silence count, controlled readiness failures and paused time, asserting waits of 1, 3, 9 s, then 60 s twice more, one start per wait, and one `daemon-exited` with `reason: "not-responding"`.

## Gates

Applies P9 (a reopen attaches the programs the Daemon's owners keep and starts none) and P11 (no Message, Terminal write or mutation is replayed by a try). P7: a try is one process start per 60 s per Project, with no polling added in the webview. `loop/rules.sh vocab` exits 0.
