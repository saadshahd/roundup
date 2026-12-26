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
| Reading real transcripts | `transcripts.py` |
| Real transcripts to bench sessions | `collect.py`, tested by `test_collect.py` |

A mark that is wrong for more than one second counts as a mistake. Each wait is right, late or
missed, and dropped when `needs-you` goes away before the answer; each stretch of `needs-you` with
nobody waiting is a false alarm.

The sessions here are generated: they find mistakes and never enter a published score. The score
comes from real sessions that stay outside this repo.

```bash
python3 bench/status/bench.py --out /tmp/runs \
  --program "claude=claude_code:$(which claude)" --app "roundup=roundup:target/release"
```

## Real sessions

`collect.py` reads what Claude Code, Codex and OpenCode keep of a session, and writes outside this repo.

```bash
python3 -I bench/status/collect.py read --out ~/bench/building --sealed ~/bench/sealed \
  ~/.claude/projects ~/.codex/sessions ~/.local/share/opencode
python3 -I bench/status/collect.py cut ~/bench/building
```

- **A person in the loop**: two typed prompts or more, one of them at least 3 s after a reply. Runs started by a
  script or an SDK, subagents, and openings used four times or more are left out.
- **Sealed**: the latest 14 days. Only counts of them are printed.
- **Waits**: a question or a plan shown, a refused permission, an interrupt, and a closing message labelled `asks`
  in `labels.jsonl`. No program writes down a permission that was allowed. For Codex it is read from the time beyond
  the command's own; for Claude Code and OpenCode an allowed permission is missing.
- **Times** are real up to a cap: 6 s for the model, 8 s for a tool, 10 s for the person. Longer ones become the cap.
- **A cut** is whole turns within 60 s: a turn's first reply, those next to a wait or a stop, and its last. Tool
  commands become the bench's own. Turns with a disputed or unlabelled closing message are not cut.

roundup needs `herdr-core` beside its binaries or on `PATH`.
