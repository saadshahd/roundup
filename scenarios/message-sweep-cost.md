# The Message sweep reads what changed (OC8721)

Module: `crates/messages` (`src/delivery.rs`, `src/failure.rs`). Ids: OC8721a–OC8721b. Work order: [#8721](https://github.com/saadshahd/roundup/issues/8721) (follows #8711; extends OC8711's class, `scenarios/daemon-owed-cost-class.md`). Terms: Message, Rail, Daemon (`GLOSSARY.md`). Principles: P10 (one idle batch). Rule 7 holds.

The owner: "prevent it from happening again or any kind of that cluster of issues". The class is SP8684's: a Daemon's periodic pass costs, per tick, what this Daemon owes now, never what the store holds in total. `spawn_push_clock` runs `failure::sweep` every 500 ms while a Message is `pending`, and each pass reads the whole Rail and every pending receiver's list, so a Message whose receiver never goes idle keeps the Daemon paying for the Rail. Measured on the owner's Mac (`rup busy` over 10 s): `sweep` 24 passes, 362 ms busy, about 15 ms a pass. The fixture is generated at 100x the owner's Rail, never committed.

**OC8721a an unchanged sweep reads no Rail.** Given a Rail 100x the owner's size and one Message `pending` to a receiver that is busy, when the sweep runs again with no Rail or Message change since its last pass, then it reads no Rail node and no receiver list, allocates under 1 MB (the pattern of `crates/terminal/tests/idle_allocations.rs`), and still returns that a Message is `pending`. Test: `oc8721a_an_unchanged_sweep_pass_allocates_under_1mb` (`crates/messages`).

**OC8721b a change wakes the sweep's read.** Given the sweep of OC8721a, when the receiver's Status changes to idle, or a Message to it is added or leaves `pending`, then the next pass reads the Rail and decides as before: the receiver's cause is shown and a batch not yet written goes out once its wait has run (EO1a, `scenarios/prompt-once.md`). Test: `oc8721b_a_changed_receiver_is_read_and_delivered` (`crates/messages`).

**OC8721c the user's first input wakes the sweep's read.** Given the sweep of OC8721a and an automatic Message `pending` to an idle receiver whose first input has not come (`admits` is false, A5556b), when the user's input reaches the receiver (`submitted`, `admit_input`) and sends no Rail event, so the receiver stays idle, then the next pass reads the Rail and writes the Message once, without a Rail event or a pending change. Before the input, the pass of OC8721a still reads nothing and the Message stays held. Test: `oc8721c_a_first_input_wakes_the_sweep_for_a_waiting_message` (`crates/messages`, fake clock, no `claude`: it fails where `submitted` leaves the cache unchanged).

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p messages -E 'test(oc8721)'` | exit 0, OC8721a–c selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
