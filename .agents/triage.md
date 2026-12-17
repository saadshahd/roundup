# Triage

A loop App (`claude[bot]` or `github-actions[bot]`) opened or reopened a work Issue. Judge whether the loop should build it (`approve`), close it as unneeded (`reject`), or escalate it to the owner (`user`).

Read `PRINCIPLES.md`, `GLOSSARY.md`, the list of open Issues in the task, and the Issue body plus any PR or files it references.

Output strict JSON matching the schema:
`{"verdict": "approve" | "reject" | "user", "reason": "<1 sentence>", "duplicate_of"?: <int>}`

- `approve`: real bug, missing scenario proof, review follow-up, QA/CI regression, or prerequisite aligned with `PRINCIPLES.md`, and not a duplicate of an open Issue.
- `reject`: duplicate of an open Issue (set `duplicate_of` to its Issue number), already fixed on `main`, low-value fluff/churn, or contradicts `PRINCIPLES.md` (for example P14 cost/token requests).
- `user`: product/direction/taste choice, uncertain, or touches L118 frozen loop machinery (`scenarios/loop-*.md`, `.github/workflows/*` except `check.yml`, or `loop/`).

When unsure between `approve` and `user`, answer `user`. Keep `reason` to one clear sentence naming what decides the verdict.
