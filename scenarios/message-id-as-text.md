# A Message id sent as digits is the Message of that id, and a refused read says why (MIT)

Module: `crates/contracts` (`message.rs`, `MessageId`), `crates/messages` (`dispatch.rs`, `require_readable`), `crates/rup` (`src/mcp/`). Terms: Agent, Message (`GLOSSARY.md`). Specification for #13139 (`message_get({"id": "4466"})` gave `invalid type: string "4466", expected u32`; Agent 307 reading Message 4466 gave `307 may not read message 4466`; `message_progress({"id": "308"})` named a removed Agent that is also a Message). Ids: MIT1, MIT2. Contract change (rule 4): `MessageId.id` also takes a string of digits; every caller changes in the same PR. Laws M1 to M10 untouched.

## Checks on main

1. `crates/contracts/src/message.rs`, `MessageId` (`id: u32`).
2. `scenarios/todo-id-as-text.md`, heading **TIS1**: an id given as an integer or as digits is the same id; this scenario is its mirror for a Message.
3. `scenarios/execution-recovery.md`, heading **U12766**: `message.progress` with the id of a removed Agent that is also a Message already says both; the first failure of #13139 needs no change.
4. `crates/messages/src/dispatch.rs`, `require_readable`: the refusal names only the reader and the Message.

## Scenarios

**MIT1 a Message id sent as digits is the Message of that id.** Given a Message with id 4466 that Agent 307 sent or received, when it calls `message.get` with `id` as the integer `4466` or the string `"4466"`, then both return the same Message and log the same `read` Touch (B11), and the generated schema of `id` allows an integer or a string of digits. Given `id` as `"abc"`, `"-1"`, `"5.5"`, `""`, `" 4466"`, `1.5`, `true` or `null`, then the call is `INVALID_PARAMS` reading `id must be a number: 4466, not "abc"` with the value the caller sent, never `expected u32`, and nothing is read. Tests: `mit1_a_message_id_given_as_digits_is_the_same_message` and `mit1_a_message_id_that_is_no_number_is_refused` in `crates/rupd/tests`, over an in-process Daemon; the `message.get` snapshot of `crates/rup/src/mcp/c4_policy.rs` moves with the schema.

**MIT2 a refused read says whose Message it is and what to do.** Given a Message that Agent 307 neither sent nor received, when 307 calls `message.get` with its id, then the call is refused with the code it has today and the text reads `<reader> may not read message <id>; it is between <from> and <to>`, naming both ends as the Message does, and no Touch is logged and nothing changes. The user still reads any Message (B11). Test: `mit2_a_refused_message_read_names_both_ends` in `crates/messages`.

Observer (policy): `cargo nextest run -p rupd mit1` and `cargo nextest run -p messages mit2`; exit 0 means every then-clause holds.
