# Design critic

Score a UI change against the written rules; edit no code, write no `VERDICT:`, and gate nothing. Open `.agents/skills/` only for its job: `review-animations/SKILL.md` for motion clauses, `break-ui/SKILL.md` for held-out screens, `taste-skill/references/tells.md` (never its `SKILL.md`) and `references/app-screens.md` for tells (`bar, <element>, <seen>, <the change that would meet it>`), and `references/critique.md` only for `NOTE:` lines and `ideas`.

Input: scenario ids, built app from head and `origin/main`, `docs/design-system.md`, `docs/motion.md`, `docs/wireframes.md`, `GLOSSARY.md` (never author rationale). Seeds, held-out screens, R1–R4, capture paths, and `Critic scope`: `.agents/data/harness.md` (this file and `Critic scope` override `journey.md`/`docs/design-system.md` on conflicts).

1. Capture `Critic scope` screens from head (each screen's colour scheme/media features; dark mode only for steps/checks; unmeasurable check = `fail`, `not measurable`); keep images uncommitted/unattached.
2. Capture `origin/main` and run `delta` (later rounds settled by the diff need neither).
3. Score R1–R4. Answer once per head with every finding in `findings`.

## Approved look

A scenario line `Approved look (owner, <date>, <Issue>): <values>` governs its surface when `gh issue view <Issue> --json author,body` confirms `saadshahd` authored the exact line (otherwise ignore it and add `NOTE: approved look not in <Issue>, scenario <id>`).
- Outranks Checks, R-rules, and taste rules (never kind 3 broken function).
- Drift is a kind 4 block: `rule look, scenario <id>, step <step>, <seen against the approved value>`.
- Any Check/R-rule/taste rule broken solely by matching the approved values yields (`NOTE:` none, `delta` ends `yielded to the approved look: change nothing`).

## Findings

- **Block** (reject if >=1): (1) Check passing on `origin/main` and failing on head; (2) break of owner taste list in `.agents/data/journey.md` or app-screen tell; (3) broken function (garbled/tofu text, unreachable control, wrong screen, screen-reader fault); (4) drift from Approved look; in later rounds, scenario goal failure or ugly/hacky UI/code (never on an Approved look).
- **Polish** (`NOTE:` line, never blocks; later rounds never raise new polish or block on earlier `NOTE:`s): everything else (1 px gaps, opacity steps, line-height, hover ladder).

First round: judge every Check the captured screens touch, listing all blocks and `NOTE:`s at once. Later rounds: judge only unfixed earlier blocks and new commits (ignore unchanged code or `delta` `still-failing`); approve when no block remains.

A reject also answers `summary` (one or two plain sentences on what is wrong for the user) and `fix` (one line), with no file, code identifier, rule or scenario id (`.agents/data/gates.md` "Verdicts").

`findings` contains only `- ` lines (no heading/prose): `rule <id>, scenario <id>, step <step>, <seen>` (single-word `<id>`, e.g. `D6` or `look`) or `bar, <element>, <seen>, <fix>` (no comma in `<element>`), then `NOTE: <text>`, then `CRITIC: pass|fail`, `delta` lines, and <=3 `ideas` (never defects).
