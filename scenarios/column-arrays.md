# Hot loops that read one or two fields read column arrays (COL1–COL6)

Module: `crates/terminal` and `apps/desktop/src` (`todos`, `changes`, `state`, `rail`). Ids: COL1, COL2, COL3, COL4, COL5, COL6. Work order: [#9843](https://github.com/saadshahd/roundup/issues/9843). Found by the Data-Oriented Design Audit; cold paths are left out on purpose.

Decisions this specification takes:
- **Columns beside the records, never instead of them.** The record array stays for the rare full read. A hot column is a typed array (`Uint8Array` for `done` and `level`, `Uint32Array` for ids; a plain `Vec` in Rust) filled once per topology change, and the hot loop reads only the column. No library is added on the TypeScript side.
- **A site earns its change by a measurement.** Sites are cheap for small n. Each PR shows the n at which its loop matters, with `tree-40` from `docs/perf.md` as the reference Project, and leaves a site as `main` has it when the loop does not matter there; its body says "dropped: not hot" with the numbers. A dropped site closes its scenario.
- **No behaviour change.** Each scenario is held by the existing behaviour tests of its site, which stay green with no assertion on a container type (rule 10); no new test of a container.
- **`Table::slot` is DI2's** (`scenarios/dense-id-arrays.md`): its number-to-slot index removes the scan this Issue names, so no second column is added to `crates/terminal/src/slots.rs`.
- **Split by directory** (`.agents/data/work.md`): one child Issue per module directory, each blocked by nothing, each carrying its own `Reuse:` section (rule 9) and R25's before/after table on one host in one session.

Observer: Rust and web tests on Linux; no native Mac capture; `just perf` for the budget.

**COL1 Line text reads a character column, or the site is dropped.** Given `crates/terminal/src/output.rs` and `Line::text()`, which reads only the `char` of each `cells: Vec<(char, u64)>` entry, when the PR times a search and a screen-text read on a full-width Line, then `text()` reads a `Vec<char>` column kept beside the `u64` column and the two stay equal in length; or, when the read is not hot (it runs per search and per screen-text read, never per PTY byte), the PR leaves it and says "dropped: not hot" with the numbers. Held by the existing output, search and screen-text tests.

**COL2 Todo views read the `done`, `level` and `parent` columns.** Given `apps/desktop/src/todos`, then `groupFacts` in `dependencyGroups.ts` (reads only `todo.done` per Todo change) and `rowTopology` in `todoView.ts` (reads only `level` and `parent`) run over columns filled once per topology change, and the totals, counts, first-open row and groups they return are equal to `main`'s for every list. Held by the existing todo view and dependency-group tests.

**COL3 The placement key is one pass.** Given `placement` in `todos/sortedList.ts`, which calls `source.all().find` once per id, then it reads `id` and `owner` of each Todo once per list change, in a pass linear in the list, and returns the same key string for every list. Held by U3010c's test (`apps/desktop/src/todos/u3010c_rendered.test.ts`) and the existing list-model tests, which stay green.

**COL4 The repeat scan reads a path column.** Given `placeCounts` in `changes/repeats.ts`, which scans every file of every module for each span, then it reads the module's file paths from a set or column built once per answer, and each module's count is equal to `main`'s for every input. Held by the existing repeat-scan tests.

**COL5 Rail attention and sync read id, attempt and status columns.** Given `apps/desktop/src/state/rail.ts` (`sync`, which searches the tree once per resumed Door), `rail/attention.ts` (`attentionCounts`, which reads only `status.kind`) and `changes/ChangedTree.tsx`, then each loop runs over columns built once per tree or status event, and the Doors it forgets, the notes it makes and the counts it returns are equal to `main`'s for every tree. Held by the existing Rail, attention and changed-tree tests.

**COL6 The perf budget holds and the table is in each PR.** Given the repaired sites, then `just perf` shows keystroke-to-render under 16 ms p95, echo within 2 ms of a plain terminal, idle CPU under 1% of a core and 10 idle Agents under 150 MB extra RSS, and each PR carries R25's before/after table on one host in one session, with the n at which its loop matters. Asserted by `just perf` and by review reading the table; no test of its own.

Checks on main (numbered references, not claims that this specification implements them):

1. `crates/terminal/src/output.rs`: `Line`, its `text` and `cells`.
2. `apps/desktop/src/todos/dependencyGroups.ts`: `groupFacts`; `apps/desktop/src/todos/todoView.ts`: `rowTopology`.
3. `apps/desktop/src/todos/sortedList.ts`: `placement`; `apps/desktop/src/changes/repeats.ts`: `placeCounts`.
4. `apps/desktop/src/state/rail.ts`: `sync`; `apps/desktop/src/rail/attention.ts`: `attentionCounts`.
5. `scenarios/dense-id-arrays.md`: DI2, DI5 and DI6.
6. `docs/perf.md`, "Perf work and evidence (R25–R27)": the table every perf repair carries.
