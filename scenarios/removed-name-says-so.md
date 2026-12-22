# A Message to a name whose Agent was removed says it was removed (RNM1–RNM2)

Module: `crates/rupd` (`selectors.rs`), `crates/agents` (`rail.rs`). Ids: RNM1–RNM2. Work order: [#11913](https://github.com/saadshahd/roundup/issues/11913) (`message.send {to: "Review PR 1886"}` failed `not found: Agent "Review PR 1886"; available Agent Rail names: …` with no name near 1886 on the Rail, so a note asking that reviewer to re-review a moved PR head never arrived and the sender could not tell a typo from an Agent that had ended and been removed). Extends H11153c (`scenarios/handoff-settled-facts.md`), which names a renamed Agent's new name, to an Agent whose Rail node is gone; narrows the `NOT_FOUND` text of U4593 (`scenarios/agents.md`, "Resolution refuses guesses").

**RNM1 a name whose Agent was removed says so and names it.** Given Agent `x` named `n` that ended and was removed from the Rail (GA11166b's "ended and been removed") and no Agent now holds `n`, when `message.send`, `todo.assign` or any call that takes an Agent is given `n`, then it fails `NOT_FOUND` as U4593 says, the text adds `the Agent named n (id) ended and was removed`, and nothing is stored, delivered or changed (U4593). Given a second Agent takes `n` afterwards, the call resolves to that Agent and no removed-Agent text appears; `name:<n>` with no holder gives the same added text. A name that was renamed away keeps H11153c's text. Tests in `crates/rupd/tests/`, real Daemon, fake `claude`: `rnm1_a_removed_agents_name_says_it_was_removed`, `rnm1_a_name_taken_again_goes_to_its_new_holder`.

**RNM2 a name no Agent ever held stays plain, and the record survives a restart.** Given a name no Agent on this Daemon ever held, when a call is given it, then the `NOT_FOUND` text of U4593 is unchanged; given RNM1's removed `x` and a Daemon restart (D6), then the added text is still given. No new RPC method, error code or Message kind; laws M1 to M10 are untouched. Tests: `rnm2_an_unknown_name_is_plain_not_found` and `rnm2_the_removed_name_record_survives_a_restart` in `crates/rupd/tests/`. Policy: P5.

## Checks on origin/main

1. `crates/rupd/src/selectors.rs` returns the former-holder text of H11153c only for a renamed Agent still on the Rail (`former_holder` in `crates/agents/src/rail.rs`).
2. `scenarios/gone-agent-calls.md`, **GA11166c**, treats an id of an Agent already ended and removed as known to the Daemon.

Observer (policy): `cargo nextest run -p rupd rnm1 rnm2`; exit 0 means every then-clause holds, exit 1 names the failing test. No real Claude or Mac observation is required.
