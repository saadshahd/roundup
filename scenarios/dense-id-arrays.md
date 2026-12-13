# Hot-path lookups keyed by a dense id read one array slot (DI1–DI6)

Module: `crates/herdr`, `crates/terminal`, `crates/messages`, `crates/agents` and `apps/desktop/src/todos`. Ids: DI1, DI2, DI3, DI4, DI5, DI6. Work order: [#9839](https://github.com/saadshahd/roundup/issues/9839).

Decisions this specification takes:
- **One id space per container, stated once at the container.** A flat array is indexed by an id its owner allocates densely (a counter that starts at 1 and never skips) or by a slot index the container itself hands out. An id issued by anything else (a SQLite row id shared by every node kind, a peer's channel number) is not dense: that site keeps its map, or indexes by row position, and the PR says so in its body.
- **Terminal's table is extended, not duplicated.** `crates/terminal/src/slots.rs` keeps its generational `Table` (TL8932d, TL9170a, TL9170b); the number-to-slot lookup gains a flat index inside it. No second table and no new crate for it.
- **No new test of a container** (rule 10): each scenario below is held by an existing behaviour test that stays green, plus one counter or measurement named here.
- **Split by directory** (`.agents/data/work.md`): one child Issue per module directory, each blocked by nothing and carrying its own `Reuse:` section (rule 9) and perf table (R25).

Observer: Rust and web tests on Linux; no native Mac capture; `just perf` for the budget.

**DI1 the herdr client keeps its calls, claims and channels in arrays.** Given `crates/herdr`, then:
- **Calls and claims.** `calls` and `claims` in `conn.rs`, keyed by the monotonic request counter `next` (starts at 1, one `fetch_add` per call), hold their entries in arrays that reuse a freed index; a reply reaches the call that sent it and no other. Held by the existing herdr call and reply tests.
- **Channels.** `Channels::live` and `orphans` in `stream.rs` are keyed by the channel number herdr's core issues. When the PR finds that numbers are small and issued from 1 upward by the core, they index an array and `deliver` takes one lookup per Data frame; when it finds they are not, the site is dropped and its body says why. Held by the existing stream tests, which show frames for an unopened channel still wait in order and are bounded by `MAX_ORPHAN_BYTES`.

**DI2 a Terminal number resolves to its slot with one array load.** Given `crates/terminal`, then:
- **Slot lookup.** `Table::slot(number)` reads a number-to-slot flat index kept inside `Table`, never a scan of every cell; `insert`, `remove` and slot reuse keep the index and the cells agreeing, and a number whose Terminal closed resolves to `None`. Held by TL8932d, TL9170a and TL9170b's tests, which stay green.
- **Program ends and stopping.** `program_ends` and `stopping` in `lib.rs`, keyed by Terminal number, live beside the Terminal's slot or in arrays indexed by the same number-to-slot index, so spawn, exit and the feed loop take no tree walk. Held by the existing program-status and kill tests.

**DI3 the Message runtime's per-Agent marks are bitsets or arrays by Agent index.** Given `crates/messages`, then `typing`, `inbox_written` and `rewrite` (sets) and `waiting` (a map to a static label) are kept in a structure indexed by the id they key, probed once per pending Message by `delivery.rs` and `note_inbox.rs` without a hash. The set half is the bitset Issue's; this scenario adds the `waiting` map and the shared id-space statement, and takes the id-space check first: when the key is a SQLite row id, the PR indexes by row position. Held by the existing delivery and inbox tests.

**DI4 the Agents registry is dense, or it is left alone.** Given `crates/agents` and `runs: Mutex<HashMap<AgentId, Agent>>`, when the PR reads how Agent ids are issued, then it changes the site only if ids come from a counter this registry owns. An `AgentId` is a node id from `nodes`, a table every kind of node shares, so the PR measures the gap between the largest id and the count of live Agents on a project of the densest seed; a gap above 4x leaves `runs` as `main` has it and the PR's body says "dropped: not dense" with the numbers. Held by the existing registration, resume and Rail tests.

**DI5 the Todo views index by row position, or by id when ids are dense.** Given `apps/desktop/src/todos`, then the maps in `todoView.ts`, `dependencyGroups.ts`, `state.ts` (`byId`), `sortedList.ts` and `finishMotion.ts`, rebuilt per `todo.*` event or per render row, become plain arrays. A Todo id is a node id shared with every other kind, so the default index is the row's position in the list the view already holds; an id-indexed array is used only where the PR shows the ids of one project are dense. Held by the existing todo view, dependency, sort and finish-motion tests, which stay green with no assertion on the container type.

**DI6 the perf budget holds and the table is in the PR.** Given the repaired sites, then `just perf` shows keystroke-to-render under 16 ms p95, echo within 2 ms of a plain terminal, idle CPU under 1% of a core and 10 idle Agents under 150 MB extra RSS, and each PR carries R25's before/after table on one host in one session. Asserted by `just perf` and by review reading the table; no test of its own.

Checks on main (numbered references, not claims that this specification implements them):

1. `crates/terminal/src/slots.rs`: `Table`, its `slot`, `insert` and `at` and the tests TL9170a and TL9170b.
2. `scenarios/terminal-slot-handle.md`: TL9170a and TL9170b.
3. `docs/perf.md`, "Perf work and evidence (R25–R27)": the table every perf repair carries.
4. `crates/agents/src/id.rs`: `AgentId`, a node id parsed from a decimal.
