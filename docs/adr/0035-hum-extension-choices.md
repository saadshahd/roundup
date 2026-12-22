# Why the hum Extension orders, bounds and guards as it does

Status: Accepted

## Decision

Each line is a choice in `extensions/hum` that the code cannot explain by itself.

### Landing and the runner

- The Project's check runs with no GitHub token in its environment, because it runs code an Agent wrote.
- An App installation token (`ghs_…`) differs from the workflow's own `GITHUB_TOKEN`, which starts no checks; the runner opens a pull request only with a token that starts them.
- `opened` writes no outbox report, because auto-merge lands it.
- The CI runner is no Project to set up and reads no issues: its Agents belong to the step, and the Project's hum reads the issues.
- A review verdict on another head approves nothing.
- A change that is unclear never merges on its own, and a path no rule places never raises the level.

### Prompts

- Untrusted text sits inside a tag that carries a hash of the text, so it cannot close its own delimiter; paths and code stay as written, since citations name them.
- A review run takes no thread, so the author's plan, questions and answers never reach the reviewer.
- A change's summary quotes no Todo thread.
- hum's setup prompt names only `rup`, `git` and `gh`, never a path of one Agent program.

### Runs

- hum sets no timer for runs: each call is an event, and a Todo past the Todos-at-once setting waits in the queue until one frees a place.
- A question keeps a Todo's run but not its place, so a waiting Todo starts.
- A restart takes back saved runs before other Todos start, so a saved run's place counts first, and every frame or action waits for that.
- A failed start is tried again by the next call, so a corrected `.hum/` file needs no restart.
- A rejected `.hum/` edit throws and the last library that loaded stays.
- Only the Todo's current step Agent is heard.
- A step is named for its Todo and not the step, number first, so a cut falls on the title.
- A Role the Project set with a Model passes none, so the Daemon applies it, and the choice is read at each spawn.
- Where no run is at hand a change guard throws rather than pass or fail.

### GitHub intake and tests

- An issue becomes a Todo only when the owner wrote it, or a loop App's issue carries the owner's thumbs-up; only the owner's comment answers an open question.
- An answer goes to the issue once; one that came from the issue is there already.
- The standalone hum CLI's token-cap key is built from parts, so the search for a remaining token cap finds none.
- `extensions/hum/test/panels.json` is checked by the Daemon's `hu93_the_daemon_accepts_every_panel_hum_builds`; `UPDATE_PANELS=1` rewrites it.
- A CI runner has no global git identity, so the runner's rebase tests set one on the clone.
