# Scenarios

A scenario is the spec for a unit of work: given / when / then, in `GLOSSARY.md` words.

- Ids are a letter and a number (`T3`); an id is taken when its heading exists. Each file states its module and ids on its `Module:` line, under its title (L50).
- A PR names the scenario ids it implements. Two prove by an observer instead of a test: W1 (root config only) and U55 (a diagnosis that changes no app file).
- Methods and events are the ones in `crates/contracts`; errors use the codes in `rpc::code`.
- Every write or read of a Todo or Pad is a Touch: `ctx.touch(verb, "todo:<id>" | "pad:<name>")`.
- Tests run without Claude, a network or a display; anything needing a real `claude` replays `spikes/hooks-state/*.jsonl`.

- Work orders live in GitHub Issues; `.agents/data/work.md` defines their fields and intake. Scenario files contain acceptance, not scheduling tables.

## Deferred past the MVP (no scenario yet)

- motion.md rows other than the Drawer slide and drag;
- Terminals named from their first command;
- the `● 1 below` line (U30 covers jumping, not the pinned line), provenance letters, the Todo `on` field and the Pad storage switch;
- Inbox, Messages, Routes, Extensions and history;
- packaging (a signed `.app`).

Product roadmap: [Workstreams, Doors and Sketches](../docs/wireframes.md#accepted-product-direction-workstreams-doors-and-sketches); it needs scoped scenarios before dispatch.

Retired ids: U3739, U3016c, U3016i, U3016j. SK1–SK12 retire with `scenarios/skill-removal.md`.

All four ids of work order #8666 (card asks) retire with their file. Owner, 2026-12-24, asked what should happen to ✋, the count of open asks on a Rail row: "Remove it", shown "Asks show only in each Agent's own Terminal. One Agent opens a PR that deletes the hand, its list and the code that reads GitHub for it." "Remove it" retires each control: the ✋ count (U393 holds again, a Rail row shows no count), its Drawer list, the card read behind it and the timer that reads Issues and PRs. The `card_asks` column stays, unread and unwritten, since MG1 drops no column while a build that reads it is kept.
