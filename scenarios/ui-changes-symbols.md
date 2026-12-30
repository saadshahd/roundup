# UI: the Logic lens lists each item's changed functions and types by name (U7695a–U7695d, retired)

Module: `apps/desktop/src/changes/` (`symbols.ts`, `ChangedSymbols.tsx`, the item's pane in `ChangesView.tsx`, the aim in `NoteBatch.tsx` and `DiffReader.tsx`), the fake App and its fixtures. Ids: U7695a, U7695b, U7695c, U7695d. Work order: [#7695](https://github.com/saadshahd/roundup/issues/7695), blocked by #7679 and #7683. Owner, 2026-11-18: "the logic's essence first" and "Changed functions, not lines"; owner, 2026-11-26: "use proper icons I don't like textual actions like these", so Trace stays the icon button of U7683f and the list adds no text action; status lines stay words. The list is the `symbols` of the finished traces (#7681: `ChangedSymbol` holds name, kind, path, spans and status, which the project's language server gave through `documentSymbol` on the changed ranges), which the Flows lens already asked for (U7683b). It builds no reader, Worker or grammar, makes no request, and adds no Daemon method or Contract change. Marking moves and renames is #7696. Reuse (rule 9): the collapsible is `ui/Disclosure.tsx` over `@ui-sdk/solid/collapsible` (#7852 replaced the Issue's `@ark-ui/solid`), the aim is U7690c's, the trace line is U7683f's; no new machinery. Size: about 300 changed lines. Observer: Vitest against the fake App for U7695a to U7695c; the isolated Chromium harness (U26) for U7695d; the language servers' symbols on three recorded diffs of Rust and three of TypeScript, counted by hand, go in the PR body as an observation record, never a CI test (rule 10). Never a native Mac capture.

**Precedence.** A design check (the critic, a D-check) that reads a decision here as a defect changes how it is drawn, never the decision. When both cannot hold, `ask` (`flag:needs-user`).

**U7695a an item of Logic lists its changed functions and types. (retired)** Retired by CHV1–CHV9 (`scenarios/ui-changes-view.md`, #12826): the list of changed functions and types, their names and kinds and the no-request rule go with call tracing.

**U7695b a language the list cannot name says nothing, and Rust says it is not traced. (retired)** Retired by CHV1–CHV9 (`scenarios/ui-changes-view.md`, #12826): the no-server, Rust-not-traced and failed-trace lines go with call tracing.

**U7695c choosing a name goes to its change, and the list removes nothing. (retired)** Retired by CHV1–CHV9 (`scenarios/ui-changes-view.md`, #12826): choosing a changed function goes with call tracing.

**U7695d the rendered lists at 1512 by 950 and at 388 px. (retired)** Retired by CHV1–CHV9 (`scenarios/ui-changes-view.md`, #12826): the captures go with call tracing.

Not wanted: a model (P9, P14); a reader, Worker or grammar of the App's own; a new Daemon method or Contract change; a text button for an action; a package changes card above a package file's diff (rejected by the owner, 2026-11-18); a label for a moved or renamed function (#7696); Plannotator (plannotator.ai) as the review surface, rejected by the owner, 2026-11-18. No test of layout or looks.

Checks on main (numbered references, not claims that this specification implements them):

1. `scenarios/call-paths.md`, CP2: the symbols and their names.
2. `scenarios/ui-changes-flows.md`, U7683b, U7683c and U7683f: the one request, the files no trace names and the trace lines.
3. `scenarios/ui-changes-lenses.md`, U7679a and U7679b: the lens and its Logic item.
4. `scenarios/ui-changes-note-labels.md`, U7690c: the aim.
5. `scenarios/ui-changes-icon-actions.md`, U7933a: icon actions.
6. `apps/desktop/src/ui/Disclosure.tsx`: the collapsible.
