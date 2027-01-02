# Timer loops

IC8900e: each `interval(`, `interval_at(`, `sleep(` and `sleep_until(` outside test code in `crates/rupd`, `crates/agents`, `crates/messages` and `crates/terminal` has a row: the file, its period and what wakes it instead of the timer, or `none: <why a timer is the signal>`. The lint `ic8900e_every_timer_loop_is_listed` (`crates/rupd/tests/ic8900e_timers.rs`) fails a file with no row and a row with no such file.

| File | Period | Wake instead |
|---|---|---|
| `crates/rupd/src/drain.rs` | 30 s repair; 1 s for a minute after an item (and after start); 100 ms while a worker runs; 2 s retry | the queue's Doorbell (A8473s), else a filesystem event in the queue folder |
| `crates/rupd/src/phone/mod.rs` | 2 s view, 500 ms recheck, while a phone is paired | not yet: `rail.changed` (#8881) |
| `crates/rupd/src/ci.rs` | 500 ms while a CI step runs | not yet: the step's output change, repair 5 s |
| `crates/rupd/src/start.rs` | 5 s sweep of the helper registry | none: a helper's death has no event |
| `crates/rupd/src/connection.rs` | 5 s check that the socket file exists | none: a removed socket file has no event to the listener |
| `crates/rupd/src/idle_end.rs` | 15 s idle end; 5 s Resource push while an Agent works | AgentStatus working wakes the 5 s push; none for idle end (reads memory only) |
| `crates/rupd/src/mac_load.rs` | 5 s read of the 1-minute and 5-minute load averages (one `load_average()` call; `mac.loadChanged`, OVL1); the process table only while the Mac is busy (RE10700) | none: load average has no event |
| `crates/agents/src/spawn.rs` | one 250 ms retry of a branch Agent's start | none: a worktree still settling has no event |
| `crates/rupd/src/extensions/lease.rs` | 5 s | none: a lease expires by time |
| `crates/rupd/src/share/guest/open.rs` | 2 s while a knock waits for the owner | none: the owner's answer has no event to the guest |
| `crates/rupd/src/machines.rs` | 60 s | none: a Machine's reachability has no event |
| `crates/rupd/src/hot.rs` | 5 s read, 3 s sample | none: runs only while a profile is requested |
| `crates/rupd/src/digest.rs` | 30 s repair; one wait to the end of a Door's quiet period; 5 s while a failed read, write or note of a settle is owed | a Rail, Todo, Pad or Message delivery event |
| `crates/rupd/src/workstream_state.rs` | 30 s | an Agent status, queue or Message event |
| `crates/rupd/src/bridge.rs` | reconnect wait 300 ms doubling to 30 s; 500 ms settle | none: the back-off is the delay |
| `crates/rupd/src/github_channel.rs` | 5 s while a CI hold is unfinished | none: `gh` sends no event |
| `crates/rupd/src/pr_watch.rs` | 60 s only while a watched PR has a pending check or armed auto-merge | a held Worktree's `agent.worktreeState`, a new watch, an Agent ending or a Rail change; each read is conditional (`If-None-Match`); none once every PR is settled |
| `crates/agents/src/events/watch.rs` | one wait to the time the adapter asks | a Terminal title or exit event |
| `crates/agents/src/steer_wait.rs` | `INTERRUPT_POLL` (at most a tenth of the interrupt bound) while an Agent works after an unacknowledged Interrupt | none: the screen has no event for a prompt that stays quiet |
| `crates/agents/src/ending.rs` | 600 s low-disk Worktree sweep | none: free disk has no event |
| `crates/rupd/src/program_status.rs` | one wait to the next due time | the next due time; a Message wakes it first |
| `crates/rupd/src/resume_turn.rs` | one wait to the next due time | a change to the due time |
| `crates/agents/src/sleep.rs` | 30 s Daemon-clock read while a due time is armed: the earliest open Wake deadline or Todo kill date (`crates/rupd/src/wake.rs`, B56b, B56e; none when no request is open) and the next due Message (`crates/messages/src/clock.rs`) | `agent.status`, Rail events, `wake_notify` or `work.notified()`; a clock jump (a sleeping Mac) has no event |
| `crates/rupd/src/extensions/supervise.rs` | one wait before a revive | none: the back-off is the delay |
| `crates/rupd/src/extensions/todo_frame.rs` | one `SETTLE` (10 s) wait after an Agent goes idle before the idle frame is sent | none: the settle is the delay |
| `crates/rupd/src/phone/name.rs` | 2 s while the phone name is looked up | none: no event announces the address |
| `crates/rupd/src/phone/serve.rs` | one 3 s grace after a reconnect | none: the grace is the delay |
| `crates/messages/src/delivery.rs` | 5 s while a failed Status or resync is owed | any event |
| `crates/messages/src/clock.rs` | 100 ms burst settle before each pass; the wait between passes, to the next due Message or 5 s while a failed confirmation is owed, is `crates/agents/src/sleep.rs`'s | `work.notified()` on new work |
| `crates/agents/src/door.rs` | scan interval | none: a scan of the machine has no event |
| `crates/agents/src/ending.rs` | one press gap; 10 to 20 ms checks | none: the gap is the delay |
| `crates/agents/src/events.rs` | one `channel_deadline` per Attempt | none: the deadline is the signal |
| `crates/agents/src/events/poll.rs` | the reads `events.rs` asks for: 500 ms while an Agent shows its start screen, 2 s while a Codex subagent is open, 500 ms while a Codex command is open | none: a screen and a log that another program writes give no event |
| `crates/agents/src/owners.rs` | one `channel_deadline` per owner | none: the deadline is the signal |
| `crates/agents/src/order_retry.rs` | one `order_pause` between tries of a first prompt's inbox write | none: the pause is the back-off |
| `crates/agents/src/first_prompt.rs` | one first-prompt bound per Attempt; 1 s Daemon-clock read while it runs | none: the bound is the signal, and a clock jump (a sleeping Mac) has no event |
| `crates/agents/src/resume.rs` | 50 ms while a resume awaits its ack | the ack bound ends it |
| `crates/agents/src/worktree_hold.rs` | WF8928g: 60 s GitHub ask while a kept branch's check runs or its auto-merge is armed | `wake` notifications from the change stream, the ref watch and an Agent's `gh` command |
| `crates/rupd/src/quota_route.rs` | 600 s read of every engine's limit, taken at the first tick and then only while an Agent works | a limit error in an Agent's hook payload refreshes at once (`watch_quota`) |
| `crates/agents/src/screen_ask.rs` | 500 ms while an Agent works with a quiet screen | none: a screen that stays quiet has no event |
| `crates/agents/src/claude_code/launch_files.rs` | 10 ms doubling to 200 ms, for a parked file | none: a file lock has no event |
| `crates/agents/src/claude_code/submit.rs` | one 100 ms pause after a paste | none: the pause is the delay |
| `crates/terminal/src/host.rs` | one settle wait; 20 ms while a Terminal ends | none: the terminal host has no exit event here |
| `crates/terminal/src/remote.rs` | one wait between attempts to reach a Machine | none: the back-off is the delay |
| `crates/agents/src/guard.rs` | 20 ms once, for a process 2 s old or less that reads an empty environment (Linux) | none: a finished `execve` has no event |
| `crates/agents/src/keychain.rs` | 1 s look at the login keychain while it is locked | none: a keychain lock has no event |
| `crates/agents/src/github_wait.rs` | one wait to the end of a GitHub refusal (GRC2); none while GitHub answers | none: GitHub sends no event when a refusal ends; a test read ending wakes its waiters |
| `crates/agents/src/wall_clock.rs` | one wait to the end of the next snooze; 60 s after a failed save; none while no row has a snooze time | a change to a snooze |
| `crates/agents/src/ending/children.rs` | 50 ms check, for at most the grace, that a stopped Agent's child programs are gone | none: a child's exit is not our child, so it has no event |
| `crates/agents/src/asks.rs` | `STORE_RETRY` (1 s) while the Ask store refuses a write | none: a full or locked disk has no event |
| `crates/rupd/src/removal/deferred.rs` | one backoff wait before retrying an unfinished removal step | none: a step fails for a cause with no event (a busy file, a running program) |
