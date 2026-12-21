# One Daemon serves a Project, and a Daemon whose App has quit ends (RL1)

Module: `crates/rupd` (startup, shutdown). Ids: RL1a–RL1c. Work order: [#11638](https://github.com/saadshahd/roundup/issues/11638). Adds no contract, RPC method or Token. Narrows D1 and S3: an App's quit ends its Daemon, and no second Daemon opens a Project's data.

**RL1a a second Daemon on one Project is refused.** Given a Daemon serving a Project, when another `rupd` starts on the same Project and data folder, even on another socket, then it exits non-zero within 9 s (RL1c's wait) with a stderr line naming the Project's lock, and the first Daemon still answers `daemon.ping`; once the first Daemon is killed, a new `rupd` on that Project starts, because the lock is the OS's and dies with its process. The App shows that stderr line as the failure of the start (S6123a) and starts no duplicate. Tests: `rl1a_a_second_daemon_on_one_project_is_refused_until_the_first_dies` (`crates/rupd/tests/d1_attached.rs`).

**RL1b a Daemon exits within a bound after its App quits, though blocking work hangs.** Given an attached Daemon with a Terminal input write stuck on a gate (the pool holds a task that does not return), when the App closes its stdin, then the Daemon stops its Terminals and the process exits within 8 s, never waiting on the stuck task. Tests: `rl1b_an_attached_daemon_exits_within_its_bound_while_a_blocking_task_hangs` (`crates/rupd/tests/d1_attached.rs`).

**RL1c a Daemon still stopping after its App closed it never makes the next start fail.** Given a Daemon whose App has closed its stdin and that is still stopping, so it holds the Project's lock for 7 s (inside RL1b's 8 s bound), when the App starts a new `rupd` on that Project, then the new Daemon waits for the lock, starts once the old one exits, and answers `daemon.ping`; no `refusing to start` line is written and the App shows no failure. The wait is 9 s, longer than RL1b's bound and inside the App's 10 s ready bound; a lock still held after it is RL1a's refusal. Tests: `rl1c_a_start_waits_out_a_daemon_that_is_still_stopping` (`crates/rupd/tests/d1_attached.rs`). Policy: the cause of #11638 is `LOCK_WAIT` (3 s) being shorter than a closed Daemon's stop (up to 8 s); the fix raises the wait only, adds no kill of another process and no retry in the App.

## Gates

Applies R1: a Daemon's exit is bounded by its own stop, never by unbounded work. This specification changes no App surface, so no visual Check applies.
