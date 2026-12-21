# The startup Context never refuses a first prompt

Module: `crates/agents`. Ids: FPC1, FPC2, FPC3, FPC4, FPC5. Acceptance for #9122, #9139 and #11524. Ownership: `crates/agents/src/steer.rs`, `crates/agents/src/spawn.rs` and tests in `crates/agents`. It adds no RPC, contract type or domain term; it bounds the Context that A5556a's startup guidance appends (`scenarios/agent-lifecycle.md`, **A5556a every user-started Agent waits for the user's input**) by B1's body limit.

## Checks on main

1. Body limit of 8192 bytes, refused with `body must be 1 to 8192 bytes` (code -32602): `scenarios/messages.md`, **B1 send**.
2. The first prompt lands once, as a Message to the child's inbox: `scenarios/agent-lifecycle.md`, **U7946c a late prompt is never a second copy**.

## Scenarios

**FPC1 The Context is cut to the room beside the prompt.** Given `agent.spawn` with a prompt of at most 8192 bytes, and a parent whose open Jobs make the startup Context longer than the room left to 8192 bytes, when the first prompt is delivered, then the delivery is `submitted`, the body holds the whole prompt, the `<roundup-context>` block is cut at a line boundary to fit and ends with a line naming what it left out (`and <n> more open Jobs`, with `n` the count left out), and the body is at most 8192 bytes. A Context that fits is delivered whole, unchanged and without that line. The prompt is never cut and the delivery is never refused for the Context's size. Test: `fpc1_a_long_context_is_cut_beside_the_whole_prompt` in `crates/agents` (a parent with 60 open Jobs and a 4 KB prompt: delivery `submitted`, body holds the whole prompt, a cut Context ending `and <n> more open Jobs`, at most 8192 bytes).

**FPC2 A prompt over the limit is refused at the spawn.** Given `agent.spawn` with a prompt longer than 8192 bytes, when it is called, then it is refused with `body must be 1 to 8192 bytes` (code -32602) before the row starts, so no Agent row, Terminal or delivery exists. Test: `fpc2_a_prompt_over_8192_bytes_is_refused_before_the_row_starts` in `crates/agents` (a 9000-byte prompt: the error, and no new row).

**FPC3 The pin line counts toward the limit at the spawn.** Given `agent.spawn` with an order or prompt and a pin whose facts or draft give it a pin line (A8645f), when the order text with its pin line, as the first delivery will carry it, is longer than 8192 bytes, then the spawn is refused with `body must be 1 to 8192 bytes` (code -32602) before the row starts, so no Agent row, Terminal or delivery exists, and when it is at most 8192 bytes the first delivery is `submitted`, never refused. A pin with no fact and no draft has no line and adds no bytes (amends FPC2's count). Test: `fpc3_a_pin_line_over_the_limit_is_refused_at_the_spawn` in `crates/agents` (a pin with facts and a prompt whose text is 8150 bytes: the error and no new row; the same pin with a 4 KB prompt: delivery `submitted`).

**FPC4 A refused spawn names the size and what counted.** Given `agent.spawn` whose order text (the `ask`, `done` and `limits` lines with the prompt as `Details`, and the pin line) is longer than 8192 bytes, when it is refused (FPC2, FPC3), then the error is code -32602, its message begins `body must be 1 to 8192 bytes` and goes on to give the byte count of the order text and the bytes over the limit, and the call starts no row. Test: `fpc4_a_refused_spawn_names_the_size_of_the_order_text` in `crates/agents` (an order with `ask`, `done`, two `limits` and a `Details` prompt of 8100 bytes: the message gives the whole order text's byte count and the excess, and no new row).

**FPC5 A first prompt the spawn accepted is never refused for size at delivery.** Given `agent.spawn` accepted an order text of at most 8192 bytes (FPC3's count), whatever its non-ASCII text, `limits` or pin, and a startup Context, when the first prompt is delivered, then the delivery is `submitted` (FPC1) and the Daemon logs no `the coordination text of <id> failed`. Test: `fpc5_an_accepted_order_text_is_delivered_not_refused_for_size` in `crates/agents` (an order of 8100 bytes with multi-byte characters in `Details`, two `limits`, a pin and a 60-Job Context: delivery `submitted` and the body at most 8192 bytes).

Policy: FPC1 to FPC5 change neither B1's limit nor the content of the Context text; only how much of it a delivery carries.
