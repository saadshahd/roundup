# A Terminal id sent as an integer is the Terminal of that id (TI13135)

Module: `crates/contracts` (`terminal.rs`, the params with `id: String`), `crates/rup` (`src/mcp/`). Terms: Agent, Terminal (`GLOSSARY.md`). Specification for [#13135](https://github.com/saadshahd/roundup/issues/13135): `terminal.screen` with `{"id":85}` failed with `invalid params: invalid type: integer `85`, expected a string (code -32602)`. Ids: TI13135. Contract change (rule 4): every Terminal method whose params carry `id: String` also takes an integer; every caller changes in the same PR. No error-code change. Laws M1 to M10 untouched. `rail.tree` shows a `terminal_id` as a number, so a caller that copies it sends an integer; this is the mirror of `scenarios/todo-id-as-text.md` (TIS1) and `scenarios/report-field-types.md` (RDT1).

## Checks on main

1. `crates/contracts/src/terminal.rs`, the params structs with `id: String`.
2. `scenarios/todo-id-as-text.md`, heading **TIS1**: an id given as an integer or as digits is the same id.
3. `scenarios/terminal-agent-id.md`, headings **TA11456a** and **TA11456b**: an id that is no Terminal is `NOT_FOUND`, and no Agent id resolves to a Terminal.

## Scenarios

**TI13135 a Terminal id sent as an integer is the Terminal of that id.** Given a running Terminal with id 85, when `terminal.screen`, `terminal.read`, `terminal.search` or `terminal.snapshot` is called with `id` as the integer `85` or the string `"85"`, then both reach the same Terminal with the same result, and the generated schema of `id` allows an integer or a string of digits. Given `id` as `"abc"`, `"-1"`, `"5.5"`, `""`, `" 85"`, `1.5`, `true` or `null`, then the call is `INVALID_PARAMS` and nothing is read or written. Given an integer that is no Terminal, then the answer is the TA11456a `NOT_FOUND`, byte-for-byte that of the same id as a string. Tests: `ti13135_a_terminal_id_given_as_an_integer_is_the_same_terminal` and `ti13135_a_terminal_id_that_is_no_number_is_refused` in `crates/rupd/tests`, over an in-process Daemon, the four tools; the Terminal snapshots of `crates/rup/src/mcp/c4_policy.rs` move with the schema.
