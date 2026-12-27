# A core session per Terminal

Module: `crates/terminal` (`core`, `reconcile`). Ids: QS1–QS7. Terms: Terminal, Agent, Daemon (`GLOSSARY.md`). Amends MC51 (`scenarios/machine-terminal-host.md`): a new local Terminal gets a herdr-core session of its own, and the session `roundup` holds only what an earlier version started. MC52–MC61 and CR8718 hold over all of roundup's sessions together. Decision and options: `docs/adr/0041-a-core-session-per-terminal.md`.

One session serves its Terminals from one queue, so output that never stops in one delays the echo of a key in every other. Measured 2026-12-27 on Linux with herdr-core 0.1.23, a flood beside a typed key: 95% of echoes within 40 to 56 ms in one session, within 1.4 to 1.9 ms in two.

A Terminal's core address is `<session>/<id>`; an address without a session is one of the shared session, so a record an earlier version wrote reads as it did. A session's name is 7 characters, `r`, three that stand for the shared session's name and three random ones, no longer than `roundup`, because the core puts it in a socket path that must fit 103 bytes on macOS.

## Checks on main

1. `crates/terminal/src/core.rs`, `Core::conn`: every Terminal of the Daemon runs over one connection to one session.
2. `crates/terminal/src/spawn.rs`, `Terminals::reattach`: finds a Terminal by its core address alone.

**QS1 each new Terminal has a session of its own.** Given a Daemon with no Terminal, when two Terminals start, then their core addresses name two sessions, neither is the shared one, and the shared session is not started. Given an Agent that already runs in either kind of session, when it starts again, then it is attached there and no session is made. Tests: `qs1_two_terminals_run_in_two_sessions`, `qs1_an_agent_started_twice_keeps_its_one_session`.

**QS2 a session ends with its Terminal.** Given a Terminal in a session of its own, when its program exits or is ended, or its start fails, then the session's core stops and its state folder is gone. A stream that ends while the program lives (CR8718a, core out of reach) ends no session; QS3 proves that a session with a live program is not ended. Ending a Terminal whose session is just then ending answers `not_found`, as for one that has ended. Tests: `qs2_an_exit_leaves_no_session`, `qs2_a_failed_start_leaves_no_session`, `qs2_ending_a_terminal_that_just_exited_says_it_is_gone`.

**QS3 a session nobody recorded is cleared.** Given a session of roundup's with no live program whose folder is unchanged for 60 s (the Daemon ended between making it and starting its program, or before it read the exit), when a Daemon opens and 60 s pass, then the session is ended as in QS2; a younger one, one with a live program and one of another name stay. Test: `qs3_a_session_without_a_program_is_cleared_and_the_rest_stay`.

**QS4 a Terminal an earlier version started goes on.** Given live Terminals in the shared session and records that name no session, when a Daemon of this version opens, then each is attached on the same pid at its address, `Restart core` keeps it, and a new Terminal beside it gets its own session. Test: `qs4_a_terminal_of_the_shared_session_goes_on_beside_new_ones`.

**QS5 a new Daemon finds every session.** Given labelled Terminals in several sessions, when a Daemon opens, then it lists all of them under their full addresses, ends, removes and attaches by MC52, and a session that does not answer within 15 s hides only its own Terminal. A Terminal that ended while no Daemon ran is shown ended, with its exit code and the text it left (`terminal.read`, because the core attaches no ended Terminal). Tests: `qs5_a_new_daemon_lists_every_session`, `qs5_a_silent_session_hides_only_its_own_terminal`, `mc58_random_sequences_keep_four_invariants`.

A session that does not answer never reads as "not running". Given an Agent whose session does not answer, or a session that does not answer and that this Daemon knows no Terminal of, when the Agent is started or resumed, then the start fails with the core's error and no program is made; once the session answers, the same start attaches the program that ran. An Agent's owner record stays when its session does not answer. A session known to hold another Terminal (this Daemon started it there, has read it there, or an owner record names it) is not asked, so it delays no start. Tests: `qs5_a_silent_session_that_could_hold_the_agent_stops_its_start`, `qs5_a_silent_session_of_another_terminal_delays_no_start`, `qs5_an_agent_of_a_silent_session_keeps_its_record_and_is_not_started_again`.

**QS6 Restart core reaches every session.** Given Terminals in several sessions, when the user presses `Restart core`, then every session's core restarts and every program stays. Tests: `qs6_restart_core_restarts_every_session`, CR8718c.

**QS7 roundup and roundup Dev stay apart.** Given the sessions of `roundup` and of `roundup-dev` under one HOME, then neither lists, restarts or clears the other's, every name is 7 lower-case characters, and a name whose folder exists is not used again. Given `socket` in herdr-core's config, where every name reaches one core, then new Terminals run in the shared session. Tests: `qs7_names_tell_the_two_apps_apart`, `qs7_one_configured_socket_keeps_the_shared_session`.

## Gates

P9: an Agent's live program is found in whichever session holds it before a start. P17 rule 5: the echo of a key does not wait for another Terminal's output; `.github/ci/measure.sh sessions` observes it on a Mac. A Machine's Terminals stay in that Machine's one session.
