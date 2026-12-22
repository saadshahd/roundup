# A name that a Continues start has renamed still reaches its Agent (CR1–CR2)

Module: `crates/rupd` (`selectors.rs`). Ids: CR1–CR2. Work order: [#11802](https://github.com/saadshahd/roundup/issues/11802) (`message.send {to: "Prompt Delivered Exactly Once"}` failed `not found: Agent "Prompt Delivered Exactly Once"; available Agent Rail names: …, Continues Prompt Delivered Exactly Once, …`, so a note telling that Agent to stop a build on the CI box never arrived). Narrows the resolution rule of U4593 (`scenarios/agents.md`, "Resolution refuses guesses") and SCL11655 (`scenarios/settlement-clear.md`).

**CR1 a name no Agent holds resolves to its one continuation.** Given an Agent `b` named `Continues <n>` or `Continues Continues <n>` (CN1, one `Continues ` per start) and no Agent on the Rail named exactly `<n>`, when any call that takes an Agent (`message.send.to`, `todo.assign.owner`, `agent.*` targets) is given `<n>` unprefixed, then it resolves to `b`'s canonical id and the call runs as if `b`'s name had been typed; where exactly one Agent matches `<n>` once its leading `Continues ` words are removed, that Agent is chosen. An Agent whose name equals `<n>` exactly still wins, and `name:<n>` stays an exact selection that never falls back. Tests: `cr1_a_name_resolves_to_its_one_continuation` (`crates/rupd/src/contract_tests.rs`, real Daemon dispatch: `message.send {to: "Prompt Delivered Exactly Once"}` stores a Message to `Continues Prompt Delivered Exactly Once`; an exact holder of `<n>` is chosen over the continuation; `name:<n>` with no exact holder is `NOT_FOUND`).

**CR2 several continuations of one name are a conflict, and no match stays not found.** Given CR1's `<n>` with two Agents whose names reduce to `<n>` (`Continues <n>` in two Workstreams), when the call runs, then it is `CONFLICT` naming `<n>` and the Workstream-qualified candidates, and nothing is stored or changed (U4593); given none reduce to `<n>`, then the `NOT_FOUND` text of U4593 is unchanged. No new RPC method, error code or Message kind; laws M1 to M10 are untouched. Test: `cr2_two_continuations_of_a_name_conflict_and_no_match_is_not_found` (`crates/rupd/src/contract_tests.rs`). Policy: P5.

## Checks on origin/main

1. `crates/rupd/src/selectors.rs`, `select`, returns `NOT_FOUND` with `available {label} Rail names` for any name no Agent holds exactly.
2. `scenarios/continues-start.md`, **CN1**, names the continuation `Continues <a's name>`.

Observer (policy): `cargo nextest run -p rupd cr1 cr2`; exit 0 means every then-clause holds, exit 1 names the failing test. No real Claude or Mac observation is required.
