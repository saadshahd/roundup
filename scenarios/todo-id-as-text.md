# A Todo id sent as digits is the Todo of that id (TIS)

Module: `crates/contracts` (`todo.rs`, `TodoId`, `DoneParams`), `crates/rup` (`src/mcp/`). Terms: Agent, Todo (`GLOSSARY.md`). Specification for #12057 (`todo_complete({"id": "529"})` gave `invalid type: string "529", expected u32`). Also specification for #13193 (`todo_assign({"id":"658","owner":"Combine Upgrade Branches"})` gave `expected u32`; its `message_get({"id":"4587"})` half is MIT1). Ids: TIS1, TIS2, TIS3. Contract change (rule 4): every Todo method whose params carry `id: u32` also takes a string of digits; every caller changes in the same PR. Laws M1 to M10 untouched. The reverse case for `message.report` is `scenarios/report-field-types.md` (RDT1).

## Checks on main

1. `crates/contracts/src/todo.rs`, `TodoId` and `DoneParams` (both `id: u32`).
2. `scenarios/report-field-types.md`, heading **RDT1**: an id given as an integer or as digits is the same id; this scenario is its mirror for a Todo.

## Scenarios

**TIS1 a Todo id sent as digits is the Todo of that id.** Given a Todo with id 529, when an Agent calls `todo_complete`, `todo_get`, `todo_reopen` or `todo_comments` with `id` as the integer `529` or the string `"529"`, then both reach the same Todo with the same result, and the generated schema of `id` allows an integer or a string of digits. Given `id` as `"abc"`, `"-1"`, `"5.5"`, `""`, `" 529"`, `1.5`, `true` or `null`, then the call is `INVALID_PARAMS` and no Todo changes. Tests: `tis1_a_todo_id_given_as_digits_is_the_same_todo` and `tis1_a_todo_id_that_is_no_number_is_refused` in `crates/rupd/tests`, over an in-process Daemon; the Todo snapshots of `crates/rup/src/mcp/c4_policy.rs` move with the schema.

**TIS2 a refused Todo id names the field and the fix.** Given a Todo call whose `id` is refused by TIS1, when the call is validated, then the error reads `invalid params: id must be a number: 529, not "abc"` with the value the caller sent, never `expected u32`. Test: `tis2_a_refused_todo_id_names_its_field_and_fix` in `crates/rupd/tests`, with one case per refused example of TIS1.

**TIS3 every Todo method that takes an id takes digits.** Given a Todo, when an Agent calls any Todo method other than those of TIS1 whose params carry `id: u32` in `crates/contracts/src/todo.rs` (`todo.assign`, `todo.update`, `todo.move`, `todo.reorder`, `todo.ask`, `todo.answer`, `todo.comment` among them) with `id` as the integer or the string of digits, then both reach the same Todo with the same result (an `owner` given by name, as in `{"id":"658","owner":"Combine Upgrade Branches"}`, assigns it), and the refused examples of TIS1 are `INVALID_PARAMS` read as TIS2 with nothing changed. Test: `tis3_every_todo_method_with_an_id_takes_digits` in `crates/rupd/tests`, one case per method.

Observer (policy): `cargo nextest run -p rupd tis`; exit 0 means every then-clause holds.
