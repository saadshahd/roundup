# Performance principle

Module: `PRINCIPLES.md` P17, `docs/perf.md` and `loop/rules.sh`. Ids: every `PP` heading in the file.

P17 holds six rules, each with a Gate (`P17.G1` to `P17.G6`) and an Observer (`P17.O1` to `P17.O6`). Each Gate and Observer is cited below, so a budget lives in one place.

**PP1 cost follows change.** Policy. Gate P17.G1 and Observer P17.O1: a fixture at 1× and 100× with the same change does work within 10%; 60 quiet seconds fire no roundup timer and start no child process. Search and export meet their response budget at 100×. Judged by the review run against the PR's two fixture runs.

**PP2 a cache is never the first fix.** Policy. Gate P17.G2 and Observer P17.O2: a write to the source that leaves a derived value unchanged until a reader, timer or miss refreshes it makes that value a cache. The PR deletes it and speeds the read, unless a with and without table (`docs/perf.md`, "Layout rewrites: audit cases") shows the cache beats every redesign tried against it. A compiled constant or a value its writer updates in the same step is no cache. A sample PR adding a timer-refreshed cache of Todo counts, with no such table, is rejected citing rule 2.

**PP3 outside state folds on its change.** Policy. Gate P17.G3 and Observer P17.O3: a copy of git, GitHub or transcript state updates on its source's change signal, or only while something is pending, or right after roundup's own act, and shows its age. A copy refreshed by a timer or a read fails review citing rule 3.

**PP4 data in the layout its hottest reader walks.** Policy. Gate P17.G4 and Observer P17.O4: a per-keystroke, per-chunk, per-event or per-tick path states allocations and time per operation before and after, on one host and one observer command (`docs/perf.md`, R25).

**PP5 the user waits on nothing roundup holds.** Policy, the owner's Mac. Gate P17.G5 and Observer P17.O5: typing echo p95 is at most 2 ms above a plain terminal with ten Agents working; a local action paints its final layout in the next frame at 16 ms p95 with no Loading frame. No CI test starts a real App or PTY for it (rule 10).

**PP6 idle costs nothing; memory follows the screen.** Policy, the owner's Mac. Gate P17.G6 and Observer P17.O6: ten idle Agents in three Projects keep every roundup process under 1% of a core over 30 minutes with children counted; web view memory is at most 400 MB with 10 Agents and 10 Terminals opened once; Daemon threads are equal at 1 and 10 Agents.

**PP7 each type of PR shows its rules.** Policy. The table in P17 names the rules a Daemon read (1, 2, 3), Daemon timer (1, 3, 6), Terminal path (4, 5), App list (1, 4, 5) and App start (5, 6) PR shows a Gate answer for; review rejects a performance PR missing one.

**PP8 one number per budget.** Given `docs/perf.md`, then its echo, web view memory and idle CPU rows give the numbers of P17 (2 ms above a plain terminal, 400 MB, 1% over 30 minutes), and the 16 ms keystroke budget and 5% idle tripwire it keeps are named as the limits of `just perf` and `just perf-keystroke`. Test `pp8_every_principle_gate_is_cited` runs `loop/rules.sh principle-gates`, which fails when `PRINCIPLES.md` names a `P<n>.G<k>` or `P<n>.O<k>` that no file under `scenarios/`, `docs/perf*` or `crates/perf/*budgets.json` cites; `just lint-web` runs it, and `loop/rules.test.sh` proves a named-but-uncited Gate fails and a cited one passes.
