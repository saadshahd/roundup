# Status bench

Plays one session in several apps and compares the mark each app shows with what is true.

A session (`sessions/*.json`) is a list of steps: what the person types, what the model replies, and
which dialogs the person answers. `play.py` runs the real agent program inside the app, against a
pretend model (`model.mjs`) that sends the session's replies at the session's pace. No run spends
usage. What is true comes from the times the model sent and the person typed, never from an app.

| Part | File |
|---|---|
| One session in one app | `play.py` |
| Every session in every app | `bench.py` |
| Counting mistakes | `score.py`, tested by `test_score.py` |
| What differs per agent program | `agents/<program>.py` |
| What differs per app | `apps/<app>.py` |

A session a program or app cannot play is printed as "not played, because …" (`CANNOT` in its file).

A mark that is wrong for more than one second counts as a mistake. Each wait is right, late or
missed; each stretch of `needs-you` with nobody waiting is a false alarm.

The sessions here are generated: they find mistakes and never enter a published score. The score
comes from real sessions that stay outside this repo.

```bash
python3 bench/status/bench.py --out /tmp/runs \
  --program "claude=claude_code:$(which claude)" --app "roundup=roundup:target/release"
```

roundup needs `herdr-core` beside its binaries or on `PATH`.
