# Hot paths pass an index handle, not an Arc or a string id

Module: `crates/terminal` (TL9840a–TL9840c) and `apps/desktop/src/terminal`, `apps/desktop/src/state` (U9840a–U9840b). Work order: [#9840](https://github.com/saadshahd/roundup/issues/9840), building on `scenarios/terminal-slot-handle.md` (TL9170b, a held handle is refused once its Terminal closes). Terms: Terminal, Rail (`GLOSSARY.md`).

A Terminal or Rail node gets a small integer index once, where it appears. A hot path passes that integer and reads its hot flags from the integer's upper bits; it touches the table or array only for the value. What a Terminal prints, what a key does and what the Rail shows do not change.

## Checks on main

1. Per-RPC string parse, lock and `Arc` clone: `crates/terminal/src/lib.rs`, `screen`, `running`, `parse_terminal_number`.
2. Table lookup per queued reply: `crates/terminal/src/stream.rs`, `type_into`.
3. A copy per chunk: `crates/terminal/src/lib.rs`, `Chunk`; `crates/terminal/src/stream.rs`, `publish`.
4. The generational slot handle the work builds on: `crates/terminal/src/slots.rs`, `Table`; `scenarios/terminal-slot-handle.md`, TL9170b.
5. String-id sets and a linear find: `apps/desktop/src/terminal/screens.ts`, `createScreens` (`holders`, `shownTo`, `viewed`, `views`, `exited`); `apps/desktop/src/terminal/stream.ts`, the `viewed.has` call.
6. The index the Rail already has: `apps/desktop/src/state/railTopology.ts`, `railTopology`, `indexed`.

## Acceptance

**TL9840a an RPC parses its id once and the reply path never looks the table up.** Given 16 live Terminals and a counter on `parse_terminal_number` and on `Table::get`, when `terminal.screen` and `terminal.write` each run 1000 times on one Terminal and 1000 terminal replies are queued to it, then each RPC parses its id once, the replies cause 0 table lookups, and every reply reaches the Terminal that was addressed. Test: `tl9840a_rpc_parses_once_and_replies_skip_the_table`, in `crates/terminal/src/slots.rs`'s tests.

**TL9840b a stale index is refused after its slot is reused.** Given an index taken from a Terminal that has since closed and whose slot a new Terminal reuses, when `screen`, `running` or a queued reply uses the old index, then each is refused and the new Terminal's screen and input are untouched. Test: `tl9840b_stale_index_is_refused_after_reuse`, in `crates/terminal/src/slots.rs`'s tests.

**TL9840c a chunk is stored once, however many subscribers read it.** Given a Terminal fed 3 MiB of seeded bytes in 8 KiB chunks and 4 subscribers at different offsets, when each reads to the end, then each receives exactly the bytes at its offsets, the Terminal's output path makes 0 per-chunk allocations for a subscriber (a counting allocator across 1000 chunks), and a subscriber behind the oldest retained offset is told it lost bytes as before. Test: `tl9840c_chunks_are_stored_once`, in `crates/terminal/tests/tl9840c_ring.rs`, its own test binary with a counting global allocator.

**U9840a the viewed, unseen and exited flags of a terminal read from one integer.** Given a Rail of 200 nodes with 40 Terminals, when a PTY output message arrives for a viewed Terminal, a hidden one and an exited one, and the Rail changes, then the unseen mark is set for the hidden one only, `exited` answers from the flag with no scan of `rail.nodes`, and the string-id sets (`viewed`, `shownTo`, `holders`, `views`) are keyed by the node's index from `railTopology`. Test: `u9840a_terminal_flags_read_from_the_node_index`, in `apps/desktop/src/terminal/screens.test.ts`.

**U9840b a closed terminal's index is never reused without a generation change.** Given a Terminal that closes and a new Terminal that takes its index, when output for the old Terminal's id arrives, then it marks nothing unseen on the new Terminal and opens no stream for it. Test: `u9840b_a_closed_index_is_not_reused_for_a_live_terminal`, in `apps/desktop/src/terminal/screens.test.ts`.

Policy: the PR carries the before/after perf table `docs/perf.md` R25 asks for (same host and session) and a `Reuse:` section (rule 9, `slotmap` or `slots.rs` for Rust). Rule 7 budgets hold unchanged; no visual Check, Token or App seam command changes. Progress and engineering questions live on #9840; the Message-id sets of `crates/messages/src/runtime.rs` belong to #9839, and the string-id sets of `watch.ts`, `rail.ts` and `attention.ts` move with U9840a only where they read the flags above.
