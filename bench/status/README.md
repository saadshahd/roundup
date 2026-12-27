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
| Labelling closing messages | `closing.py`, by `closing-rules.md` |
| Sealed sessions, once, counts only | `sealed.py`, tested by `test_sealed.py` |
| The score on your own sessions | `own_sessions.py`, tested by `test_own_sessions.py` |
| The newest versions, each night | `nightly.py`, tested by `test_nightly.py` |

`"turns_to": "subagent"` opens a waiting subagent's own view in a program that needs it (`SUBAGENT_VIEW`).
A reply marked `"woken"` answers no prompt, so a program that never starts a turn itself plays without it
(`WAKES`).

A session a program or app cannot play is printed as "not played, because …" (`CANNOT` in its file).

A mark that is wrong for more than one second counts as a mistake. Each wait is right, late or
missed. One whose `needs-you` goes away before the answer is missed too. Each stretch of `needs-you` with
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

## The score

`sealed.py` plays a sealed folder once in every app and writes counts, never a session's id, text or own result.
Each run adds a line to the ledger beside the folder; the same set with the same app version runs again only with
`--again REASON`. A session that does not play in one app is left out for all.

```bash
python3 -I bench/status/sealed.py ~/bench/sealed/sessions --out counts.json \
  --program "claude=claude_code:$(which claude)" --app "roundup=roundup:target/release" --app "herdr=herdr:$(which herdr)"
```

To score your own sessions, run `python3 -I bench/status/own_sessions.py` and follow it: it collects, labels and
plays, and all of it stays in `~/roundup-bench`.

## Each night

`nightly.py` plays the newest release of each agent program and rival, and says which version is new.
`nightly.json` holds the versions never to install, and whether rivals' counts may be public.

`nightly.proposed.yml` is a proposal: nothing runs until the owner, who alone changes the workflows (L118),
installs it. It runs vendors' newest programs, so the job holds no secret and can only read the repo.

1. `git mv bench/status/nightly.proposed.yml .github/workflows/status-nightly.yml`
2. For rivals' counts, make a key pair on your computer and commit only the certificate. Anyone can download
   a run's artifacts, so the private counts are kept only encrypted to it, and thrown away without it.

   ```bash
   openssl req -x509 -newkey rsa:4096 -nodes -days 3650 -subj /CN=status-bench \
     -keyout ~/status-bench.key -out bench/status/nightly.pem
   ```

   To read one night's counts:

   ```bash
   openssl cms -decrypt -inform DER -in private.cms -inkey ~/status-bench.key
   ```
3. In `nightly.json`, `skip` holds the versions never to install, and `"rivals_in_public_data": true` puts
   rivals' counts in the public file.
4. `gh workflow run status-nightly` tries it once.

roundup needs `herdr-core` beside its binaries or on `PATH`.
