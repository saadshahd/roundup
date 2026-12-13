# Short-lived allocations on per-byte, per-frame and per-keystroke paths are gone (SA1–SA7)

Module: `crates/herdr`, `crates/terminal`, `crates/messages`, `apps/desktop/src/terminal`, `apps/desktop/src/keys` and `apps/desktop/src/{rail,state,ui,pads}`. Ids: SA1, SA2, SA3, SA4, SA5, SA6, SA7. Work order: [#9844](https://github.com/saadshahd/roundup/issues/9844).

Decisions this specification takes:
- **Make the allocation unnecessary, not the container smaller.** A site builds its value in place, keeps one reusable buffer per owner, keeps a collection sorted where it is written, or compares a scalar. Swapping `Vec` for `SmallVec` alone does not meet a scenario; an inline-capacity type is used only where a small bounded collection remains after that.
- **No behaviour change.** Each scenario is held by the existing behaviour tests of its site, which stay green with no assertion on the container type (rule 10). No new test pins an allocation count unless the PR shows a cheaper test cannot fail for the break.
- **Split by directory** (`.agents/data/work.md`): one child Issue per scenario, none blocked by another, each carrying its own `Reuse:` section (rule 9; `smallvec` is already a `crates/terminal` dependency, `arrayvec` is the fixed-bound candidate) and R25's before/after table.
- **Cold paths stay.** A site that runs once per spawn, open or settings change is left as `main` has it.

Observer: Rust and web tests on Linux; no native Mac capture; `just perf` for the budget; `just perf-keystroke` is user-run.

**SA1 a herdr DATA frame and its credit refund reach the wire without a heap copy per frame.** Given `crates/herdr`, then the reader loop in `conn.rs` hands a DATA payload to the stream without `payload.to_vec()` per frame (a pooled or reference-counted buffer shared with `Ev::Data` consumers in `stream.rs`), and `wire.rs` `frame` writes into a caller-held or inline-capacity buffer, so the 4-byte credit refund of `stream.rs` takes no `Vec`. Held by the existing herdr stream, credit and wire tests: frames for an unopened channel still wait in order and stay bounded by `MAX_ORPHAN_BYTES`.

**SA2 a terminal query reply and a keystroke write take no `Vec`.** Given `crates/terminal`, then `stream.rs` builds each query reply directly in the `Keys` `SmallVec` instead of a `Vec<u8>` that is then copied, and `input.rs` `write_completed` takes its bytes as a slice or the `Keys` type, so a keystroke RPC allocates no `Vec`. Held by the existing query-reply and input tests.

**SA3 a delivery tick collects no intermediate `Vec`.** Given `crates/messages`, then the `collect::<Vec<_>>` chains of `delivery.rs` and `note_inbox.rs` become iterator chains, or fill a buffer the runtime keeps between ticks. Held by the existing delivery and inbox tests.

**SA4 a rendered terminal frame allocates no per-row array or settings string.** Given `apps/desktop/src/terminal`, then `emulator.ts` `onRender` fills one row buffer kept by the emulator rather than `Array.from({ length: rows })` with a string per row, and detects a settings change by comparing a numeric version bumped where a setting is written, never an array joined with `|`; `chunks.ts` drains into a buffer kept by the queue, with an index in place of `queue.shift()`; `stream.ts` and `pictures.ts` take no object per message and no arrays or `Map` per placeholder cell or reconcile. Held by the existing emulator, chunk, stream and picture tests.

**SA5 a keydown scans the registry without building arrays.** Given `apps/desktop/src/keys/registry.ts`, then `registrations` is an array kept sorted when a registration is added or removed, and resolving a keydown scans it with no spread, `filter` or `sort`; two registrations that tie resolve in the order they did before. Held by the existing registry and shortcut tests.

**SA6 layout, pointer-move and Pad-transaction paths allocate nothing per node, row or transaction.** Given `apps/desktop/src/rail/layout.ts` and `state/railTopology.ts`, `ui/sortable.tsx` and `pads/headingFolds.ts`, then a layout run reuses its node arrays, a pointer move reuses one rectangle record per row, and a ProseMirror transaction that changes no heading reuses the previous fold `Set` and array. Held by the existing rail layout, sortable and heading-fold tests, and for the budget by SA7.

**SA7 the perf budget holds and the table is in each PR.** Given the repaired sites, then `just perf` shows keystroke-to-render under 16 ms p95, echo within 2 ms of a plain terminal, idle CPU under 1% of a core and 10 idle Agents under 150 MB extra RSS, and each PR carries R25's before/after table on one host in one session. Asserted by `just perf` and by review reading the table; no test of its own.

Checks on main (numbered references, not claims that this specification implements them):

1. `crates/herdr/src/conn.rs`, `crates/herdr/src/wire.rs`, `crates/herdr/src/stream.rs`.
2. `crates/terminal/src/stream.rs`, `crates/terminal/src/input.rs`.
3. `crates/messages/src/delivery.rs`, `crates/messages/src/note_inbox.rs`.
4. `apps/desktop/src/terminal/emulator.ts`, `chunks.ts`, `stream.ts`, `pictures.ts`.
5. `apps/desktop/src/keys/registry.ts`, `rail/layout.ts`, `state/railTopology.ts`, `ui/sortable.tsx`, `pads/headingFolds.ts`.
6. `docs/perf.md`, "Perf work and evidence (R25–R27)": the table every perf repair carries.
