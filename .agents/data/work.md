# Work orders

Open GitHub Issues the user wrote, and those a loop App filed or the roundup App reported that the user or triage approved with a thumbs-up, are the only work orders; the repository is public, so no one else's Issue runs, whatever its labels (L34), unless the user, and only the user, put a thumbs-up on it: its title and body are then the work order, until anyone but the user or a loop App edits either at or after that thumbs-up (L128). Any other stranger's Issue is sorted into `stranger:triage`, which waits for the user, or `stranger:drop` (L128). Scenario files hold acceptance specifications, never scheduling tables. Search existing Issues and PRs before creating work; update the existing Issue when it already owns the gap.

An Issue contains an outcome, scope, regression requirements, and these single-line fields:

```text
Scenarios: U83
Specification: [scenarios/ui-surfaces.md](https://github.com/saadshahd/roundup/blob/main/scenarios/ui-surfaces.md)
Key: U83
Priority: 1
Mode: implement
```

A work order fits one 25-minute run: one module directory, about 800 changed lines, verification by one command that runs under 5 minutes; a larger ask becomes child Issues, each blocked by the one it follows. An API change and all its callers stay one work order, up to about 1,000 lines, when a split would leave two interfaces live.

Mode is `implement` or `specify`; a specification Issue may propose new scenario headings and files, while an implementation Issue requires them on main. An omitted Mode is `implement`. An implementation Issue whose scenarios are not on main runs as `specify` first: that build run adds them, then edits the Issue's Scenarios line to name their IDs and keeps `Mode: implement`.

An Issue with no `Key:` line is a request, such as a bug report: the queue builds it as `Mode: specify` with Key `issue-<number>` and Priority 50. That build run adds the request's scenarios, then edits the Issue to add the fields above (L34).

Key is an immutable branch identity: letters, digits and single hyphens; its Builder branch is `build/<key>`. Priority is 0 (first) through 100 (last). Native GitHub blocked-by dependencies hold Issue numbers; a dependency closed as completed or as not planned frees work, and a not-planned one is never added. Malformed orders and duplicate Keys need engineering repair, not user escalation. A dependency cycle must be corrected before execution.

An App report is an error report the roundup App files through the user's account. Triage judges it first (`.agents/triage.md`): it approves what needs building and closes a duplicate, a fault already fixed and a correct refusal with a reply. Reopening a closed report builds it (L34).

An open work order is queued as soon as it exists; add its native dependencies when you file it. Routine engineering decisions use the accepted product/design documents. New specifications must merge before their implementation Issue is eligible: make it blocked by the specification Issue and close that Issue from its specification PR.

A Builder reads its Issue; the loop names it in the PR (L82): `Closes #<number>` when the PR changes a file outside `scenarios/` and adds the tests an implementation Issue's scenarios name (`.agents/data/pr.md`), else `Refs #<number>`. A specification-only or partial PR leaves implementation work open. A test name, deleted branch or merged unrelated PR cannot complete work alone; when merged PRs already met the acceptance, an empty `build/<Key>` PR does, once its review runs a test that asserts each then-clause (`.agents/builder.md`). A genuine product question goes in the build run's `ask` (`.agents/builder.md`), which labels the Issue `flag:needs-user` and holds it until the user removes the label (L79); keep engineering repairs in the loop.

GitHub Issues own priority, dependencies and progress. `.agents/data/journey.md` owns the goal and acceptance evidence. `python3 loop/orders.py ready --json` prints the current derived queue; an API failure stops intake visibly.
