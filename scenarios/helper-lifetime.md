# A helper ends when the last process that needs it ends (HL8977)

Module: `crates/rpc` (the helper process registry, beside the spawn helper of CS8908a), `crates/rupd` (`dns-sd`) and `scenarios/` only for this specification. Ids: HL8977a–HL8977c. Work order: [#8977](https://github.com/saadshahd/roundup/issues/8977) (split from #8917, its bar 3; related #8895). Terms: Daemon, Terminal, Project (`GLOSSARY.md`).

Seen on 2026-12-07: 16 `herdr-core --hc-launchd` servers, 10 hours to 7 days old, whose starting process was gone, and `dns-sd` children left by a killed Daemon. A helper is a long-lived program roundup starts for a process (a Daemon, the App) and that process alone needs. A `herdr-core` server is no helper: it serves every Terminal of its session, and the next Daemon reattaches them after its starter ends (MC51, CR8718a). Tests end the cores they start (MC59b, TP11049a).

## Checks on main

1. `crates/rupd/src/phone/name.rs`: the place roundup starts `dns-sd`.
2. `scenarios/daemon-child-processes.md`, CS8908a and CS8908b: the one spawn helper every child goes through.

**HL8977a a helper records who needs it.** Given a process starts a helper, when it starts, then the helper is recorded with the id of each process that needs it (the Daemon's pid, the App's pid), and a second process that starts the same helper for the same Project adds its id to that record and starts no second helper. Tests: `hl8977a_a_second_user_shares_one_helper`, in `crates/rpc` (a fake helper is a `sleep`).

**HL8977b a helper ends when its last user ends.** Given a helper with one or more users, when the last live user ends (exits, is killed, or its pid is gone at the next check), then the helper is ended within 5 s: TERM, then KILL after 2 s if it still runs, and the Daemon that notices logs one `info` line with the count ended. A helper that another user still needs, whether another Project's Daemon or the App, keeps running and is never signalled (policy: independent review traces the live-user check). A helper whose users were all gone before the Daemon started, such as a `dns-sd` left by an earlier Daemon, is ended by the first check after start. Tests: `hl8977b_a_helper_ends_within_5_s_of_its_last_user`, `hl8977b_a_helper_in_use_by_another_process_keeps_running`, `hl8977b_a_helper_ignoring_term_is_killed_after_2_s`, `hl8977b_one_info_line_names_the_count`, in `crates/rpc` (a user is a `sleep` process, a helper another `sleep`; no real `herdr-core`, `dns-sd` or `claude`).

**HL8977c every helper roundup starts is recorded, and no core is.** Given the crates `terminal` and `rupd`, when a source lint test reads their text, then a `dns-sd` start goes through the helper registry of HL8977a, a `herdr-core` start does not, since the registry ends what it records, and any other path fails with its path and line. The test reads text only and runs under 1 s. Test: `hl8977c_dns_sd_starts_through_the_registry_and_a_core_never_does`, in `crates/rpc` (policy: the allowed file list is the registry alone, so an exemption is a reviewed diff).

Not in scope: Agent processes (#8917), asking the user to clean anything up (never).

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p rpc -E 'test(hl8977)'` | exit 0, every named test selected | command, exit code, failed or missing test |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
