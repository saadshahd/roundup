# Boolean arrays and small-integer sets are bitsets (BS1–BS6)

Module: `crates/messages`, `crates/terminal`, `crates/agents`, `apps/desktop/src/todos`, `apps/desktop/src/ui` and `apps/desktop/src/rail`. Ids: BS1, BS2, BS3, BS4, BS5, BS6. Work order: [#9845](https://github.com/saadshahd/roundup/issues/9845) (follows DI1–DI6 in `scenarios/dense-id-arrays.md`).

Decisions this specification takes:
- **One bit per id, membership by shift and mask.** A `Vec<bool>`, `boolean[]` or `HashSet`/`BTreeSet`/`ReadonlySet` of a small integer becomes a bitset: `fixedbitset::FixedBitSet` in Rust, a `Uint32Array` of words in TypeScript, one `number` mask where the width is a small depth. A copy per update becomes a word-array copy, or an in-place flip with a version bump.
- **Same id space as the dense-id arrays.** A bitset is indexed by the id or row index DI1–DI6 decide for the array it sits beside, stored beside it. A site whose id DI-space finds sparse keeps its set, and the PR's body says "dropped: not dense" with the numbers. Pids (`crates/agents/src/guard.rs`) and `pads/headingFolds.ts` positions are sparse and stay as `main` has them.
- **No new test of a bitset** (rule 10): each scenario is held by the existing behaviour tests, which stay green with no assertion on the container type.
- **Split by directory** (`.agents/data/work.md`): one child Issue per module directory, each carrying its own `Reuse:` section (rule 9; `fixedbitset` for Rust, native `Uint32Array` for TypeScript, with at least one other maintained candidate such as `bitvec` named and rejected on a specific cost) and R25's before/after table.

Observer: Rust and web tests on Linux; no native Mac capture; `just perf` for the budget.

**BS1 the Message runtime's per-Message marks are bitsets.** Given `crates/messages`, then `typing`, `inbox_written` and `rewrite` in `runtime.rs` (and the `HashSet<u32>` of Message ids in `inbox.rs`, `note_inbox.rs`, `plan.rs` and `failure.rs`) are bitsets keyed by Message id, probed once per pending Message by `delivery.rs` and `note_inbox.rs` without a hash. Message ids come from a table the Daemon owns; the PR checks the gap between the largest id and the live count first and keeps the set where it exceeds 4x. Held by the existing delivery, inbox and failure tests.

**BS2 the Terminal feed loop reads its stop mark by bit.** Given `crates/terminal` and `stopping: Mutex<BTreeSet<u64>>` in `lib.rs`, then the feed loop's between-frame check tests one bit indexed by the Terminal's slot (DI2), and a closed Terminal's bit clears when its slot is reused. The PR reads the existing check before changing it. Held by the existing Terminal kill and stop tests.

**BS3 the stray-process scan clears a bitset.** Given `seen: Vec<bool>` in `crates/agents/src/scan.rs`, then it is a bitset cleared by one word fill per check; `guard.rs`'s pid set is untouched. Held by the existing scan tests.

**BS4 the Todo and drop views keep visibility and legality as bitsets.** Given `apps/desktop/src/todos` and `apps/desktop/src/ui`, then `visibility` in `dependencyGroups.ts` and the `legalGaps` result in `treeDrop.ts` (read once per pointer move) are `Uint32Array` bitsets indexed by row position. The Todo-id sets in `dependencyGroups.ts`, `state.ts`, `todoView.ts` and `finishMotion.ts` stay `ReadonlySet<number>`: a Todo id is the `nodes.id` key shared with every node kind, so a bitset by id grows to the largest node id, and each set is probed across two lists (before and after an update), so a row position changes between the probes (DI1, DI5). Held by the existing Todo view, dependency, finish-motion, tree-drop and sortable tests.

**BS5 the Rail trail is one mask.** Given `trail: readonly boolean[]` in `apps/desktop/src/rail/layout.ts`, then a row's trail is one `number` bitmask by depth, a child's trail a shift and an or of its parent's, with no array copy per row. Held by the existing Rail layout tests.

**BS6 the perf budget holds and the table is in the PR.** Given the repaired sites, then `just perf` shows keystroke-to-render under 16 ms p95, echo within 2 ms of a plain terminal, idle CPU under 1% of a core and 10 idle Agents under 150 MB extra RSS, and each PR carries R25's before/after table on one host in one session. Asserted by `just perf` and by review reading the table; no test of its own.

Checks on main (numbered references, not claims that this specification implements them):

1. `scenarios/dense-id-arrays.md`: DI2, DI3 and DI5.
2. `docs/perf.md`, "Perf work and evidence (R25–R27)": the table every perf repair carries.
3. `crates/messages/src/runtime.rs`: `typing`, `inbox_written`, `rewrite`.
4. `crates/terminal/src/lib.rs`: `stopping`.
5. `crates/agents/src/scan.rs`: `seen`.
6. `apps/desktop/src/ui/treeDrop.ts`: `legalGaps`; `apps/desktop/src/rail/layout.ts`: `RailRow`.
