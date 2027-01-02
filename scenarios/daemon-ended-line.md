# Ending a silent Daemon leaves one line in shell.log (DE13602)

Module: `apps/desktop/src-tauri`. Ids: DE13602a. Work order: #13602. Adds no contract, RPC method or Token, and no change to when the App ends or restarts a Daemon (RL11661b and RD13383d stay as they are). Report: on Dev 41074 `todo_complete` failed twice ("got no answer from the Daemon within 10 s", then "the connection closed before the reply"), the Project's `rupd` was replaced 4 minutes later, and `shell.log` held no line saying why.

**DE13602a ending a Daemon that stopped answering writes one line with the cause.** Given an open Project whose Daemon stops answering `daemon.ping` (or whose connection does not become ready), when the App ends that run, then `shell.log` holds one line at `warn` from target `roundup::shell` that names the reason (the ping or connection failure that ended the run), the last step the Daemon reached (`connect`, `attest`, `daemon.ping` or the last call answered), and, when a replacement starts, the new process id; no Project path, prompt or other content is in the line. The line is written at the end, never a second one for the same run, and the existing reopen timing is unchanged. Asserted by planned test `de13602a_ending_a_silent_daemon_logs_reason_step_and_new_pid` in `apps/desktop/src-tauri/tests/silent_daemon/mod.rs`: a fake Daemon that stops answering is ended, its replacement starts, and the read of `shell.log` holds exactly one such line with the reason, the step and the replacement's pid. Policy: the line goes through the `log` facade at target `roundup::shell`, as `apps/desktop/src-tauri/src/diagnostics.rs` `failure` does for other shell failures.

**Open question on the Issue.** The report's 13:06 to 13:10 gap (`todo_complete` timing out under a load average of 19.8, a `rupd` replaced with no `rupd.log` line) has no known cause; DE13602a makes the next occurrence name it. If the next line shows the App ended a Daemon that was only slow, whether the 10 s bound should tolerate load is a separate decision.

## Checks on main

1. `apps/desktop/src-tauri/tests/silent_daemon/mod.rs`, `rl11661b_a_daemon_that_stops_answering_is_ended_and_its_project_reopens`: the end and reopen still happen.
2. `apps/desktop/src-tauri/tests/silent_daemon/mod.rs`, `rd13383d_a_daemon_ended_for_silence_is_started_again_every_60_seconds`: reopen timing is unchanged.
