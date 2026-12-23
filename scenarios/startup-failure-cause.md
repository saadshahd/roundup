# A failed Project start names its cause (SF12202)

Module: `apps/desktop/src-tauri` (`daemon.rs`, `start` and `failure_text`) and `scenarios/` only for this specification. Ids: SF12202a–SF12202b. Work order: [#12202](https://github.com/saadshahd/roundup/issues/12202). Terms: Daemon, Project (`GLOSSARY.md`). Extends S1, S5810a and S6505b; changes no refusal text.

Seen on 2026-12-23: a Project's start failed with the first line `rupd: info: ended 1 helper(s) with no user; rupd did not answer daemon.ping within 10s`, while the Daemon's own tail read `serving … (open 118.01 ms, bound 175.00 ms)`. The headline named a routine `info` line as if it were the cause, and the timeout did not say which step stalled after the Daemon was bound.

## Checks on main

1. `apps/desktop/src-tauri/src/daemon.rs`, `failure_text`: takes the last non-empty stderr line as the headline.
2. `apps/desktop/src-tauri/src/daemon.rs`, `start` and `connect_after_bound`: one timeout covers the bound line, connect, attest and ping.
3. `apps/desktop/src-tauri/tests/app/start.rs`, `s1_a_daemon_silent_past_the_ready_bound_is_internal` and `s1_a_daemon_that_accepts_connections_but_never_answers_ping_is_silent_past_the_bound`: the timeout stays `INTERNAL` and keeps its text.

**SF12202a a routine log line is never the headline of a failed start.** Given a Daemon that fails to start (exits, stays silent past the ready bound, or refuses) and whose stderr ends with a line that is not a failure, one that starts `info:` or `rupd: info:`, or the `serving` line, when the App reports the failure, then the first line of the message is the last stderr line that is not such a line, or `rupd <cause>` when every line is one; the full tail follows unchanged, and a refusal such as S5810a's still leads. Failing input: stderr `Local data is incompatible with this build.` then `info: ended 1 helper(s) with no user`, which today leads with the `info` line. Test: `sf12202a_an_info_line_never_leads_a_failed_start`, in `apps/desktop/src-tauri/tests/app/start.rs`, a fake Daemon script per ending, asserting the first line and that the tail still holds the `info` line.

**SF12202b a silent bound Daemon names the step that stalled.** Given a Daemon that wrote its bound line and then does not finish connecting, attesting or answering `daemon.ping` within the ready bound, when the bound passes, then the message names the step reached (`bound notification`, `connect`, `attest` or `daemon.ping`) beside the bound, still `INTERNAL`, and the child is stopped and its socket removed as before. A Daemon that never writes the bound line keeps `did not answer daemon.ping within <bound>` (S1). Test: `sf12202b_a_timeout_after_the_bound_line_names_the_step`, in `apps/desktop/src-tauri/tests/app/start.rs`, a listener that holds the connection without answering (the fixture of the existing ping test) and one that never accepts, asserting the step name in each message.

Not in scope: why the Daemon of the report did not answer within 10 s (record findings on #12202), retry timing (S6505b), any change to what rupd logs.

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
