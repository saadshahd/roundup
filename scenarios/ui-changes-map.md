# UI: a thin change map beside the list shows the change's shape and opens an item by its block (U8012a–U8012c, retired)

U8012a, U8012b and U8012c retired by CHV1–CHV9 (`scenarios/ui-changes-view.md`, #12826): the grey strip beside the code goes. U8012b was retired earlier by CVF1a (`scenarios/ui-changes-viewed.md`): a block had no viewed state.

Module: `apps/desktop/src/changes/` (a map beside `ChangedTree.tsx`, `styles.css`, `copy.ts`), the fake App and the U26 harness. Ids: U8012a, U8012b, U8012c. Work order: [#8012](https://github.com/saadshahd/roundup/issues/8012), after #8011 (steps); the chain is #8009 (rows and tabs), #8010 (open on code), #8011, #8012. Owner, 2026-11-26/27, on the Changes list: "Too many steps to reach code"; decided: "Add it". No Daemon method, Message or contract change: the blocks read the listing, the counts (U7678a) and the marks (U7680a) the view already holds. Size: about 350 changed lines.

**Precedence.** A design check that reads a decision here as a defect changes how it is drawn, never the decision. When both cannot hold, `ask` (`flag:needs-user`).

**U8012a the map holds one block per item, and a click opens it. (retired)** Retired by CHV1–CHV9 (`scenarios/ui-changes-view.md`, #12826): the blocks, the click and the block's name go.

**U8012b the map shows progress through the whole change. (retired)** Retired by CHV1–CHV9 (`scenarios/ui-changes-view.md`, #12826): the viewed blocks go.

**U8012c the map sits in the scrollbar's place at 1512 by 950 and at 388 px. (retired)** Retired by CHV1–CHV9 (`scenarios/ui-changes-view.md`, #12826): the strip's place and captures go.

Not wanted: a second scrollbar beside the map; a column the map adds to the list; a block per file, per symbol or per line; a Daemon method or contract change; a Vitest test of looks (rule 10).

Checks on main (numbered references, not claims that this specification implements them):

1. `scenarios/ui-changes-rows.md`, U8009a and U8009d: the rows, the sketch and the captures.
2. `scenarios/ui-changes-viewed.md`, U7680a and U7680b: the marks and the next item.
3. `scenarios/ui-changes-modules.md`, U7678a and U7678b: the counts and the noise rows.
4. `scenarios/ui-changes-lenses.md`, U7679a and U7679f: the lens and the 14-module fixture.
5. `scenarios/ui-changes-open-on-code.md`, U8010a: opening an item.
6. `scenarios/ui-changes-steps.md`, U8011b: the hidden viewed rows.
