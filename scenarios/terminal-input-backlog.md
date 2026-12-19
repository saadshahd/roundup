# A busy Terminal keeps taking input

Module: `crates/terminal`; tests in `crates/terminal/src/` and `crates/terminal/tests/`. Ids: TI11066a–TI11066b. Work order: [#11066](https://github.com/saadshahd/roundup/issues/11066). Terms: Terminal, Daemon (`GLOSSARY.md`). Neighbours: R15 (`scenarios/perf.md`) paces its writes around the refusal; TE9112b (`scenarios/terminal-echo-latency.md`) keeps echo ahead of a flood.

A user's running Terminal answered a write with `terminal 9 is not reading its input` while the Daemon ran hot (cpu above 30%, a broken-pipe connection beside it, 22 Agents running). `Handle::enqueue` (`crates/terminal/src/lib.rs`) refuses with CONFLICT once 16 writes (`WRITE_BACKLOG`) wait for the input task, whatever their size, so a burst of small writes (fast typing or a paste split into chunks) behind one slow write is refused although the Terminal is alive. No contract, App seam command or Token changes.

## Checks on main

1. The refusal and its bound: `crates/terminal/src/lib.rs`, `Handle::enqueue`, `WRITE_BACKLOG`.
2. The input task that drains it: `crates/terminal/src/stream.rs`, `type_queued`, `type_one`.
3. The paced writer that relies on the refusal: R15 in `scenarios/perf.md`.

## Acceptance

**TI11066a a burst behind a slow write is accepted, in order.** Given a Terminal whose input writer is blocked on one write, when 64 further one-byte `terminal.write` calls arrive while it is blocked, then every call returns success, and once the writer is released the program has received all 65 writes' bytes exactly once and in order. Test: `ti11066a_a_burst_behind_a_slow_write_is_accepted_in_order` (`crates/terminal/src/`, a blocking test writer behind `type_queued`).

**TI11066b a Terminal that stops reading is refused by bytes, naming itself, and recovers.** Given the Terminal of TI11066a and a bound on unread input bytes (a constant, not growing with the burst), when writes beyond that bound arrive while the writer stays blocked, then the first call past it is CONFLICT with `terminal <id> is not reading its input` and nothing past the bound is stored; when the writer is released, the queued bytes arrive in order and the next write is accepted. R15's paced writer still sees at most one unread write. Test: `ti11066b_a_stalled_writer_refuses_past_the_byte_bound_then_recovers` (`crates/terminal/src/`).
