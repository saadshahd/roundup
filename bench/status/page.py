"""Builds the private page: page.py RUNS_DIR NOTES.json OUT_DIR. Generated sessions only."""

import json
import shutil
import sys
from pathlib import Path

from score import score, total

HERE = Path(__file__).resolve().parent
# The container's own sign-in warning says nothing about a session.
NOISE = ("apiKeyHelper", "CCR_")


def clean(text):
    lines = [line.rstrip() for line in text.splitlines() if not any(n in line for n in NOISE)]
    return "\n".join(lines).rstrip()


def card(run, about):
    if run["source"] != "generated":
        raise SystemExit(f"{run['session']} is a real session; its screens stay off the page")
    zero = run["truth"][0]["t"] if run["truth"] else run["end"]
    near = lambda points, key: [{"t": round(p["t"] - zero, 2), "mark": p[key]} for p in points]
    return {
        "session": run["session"], "about": about[run["session"]], "program": run["program"],
        "app": run["app"], "failure": run["failure"] or run.get("cannot"), "end": round(run["end"] - zero, 2),
        "truth": near(run["truth"], "state"), "marks": near(run["marks"], "mark"),
        "mistakes": [] if run["failure"] or run.get("cannot") else score(run)["mistakes"],
        "frames": [{"t": round(f["t"] - zero, 2), "text": clean(f["text"])} for f in run["frames"]],
    }


def read(runs_dir):
    return [json.loads(p.read_text()) for p in sorted(Path(runs_dir).glob("*.json"))]


def rows(runs, rank):
    pairs = sorted({(r["program"], r["app"]) for r in runs if r["app"] in rank}, key=lambda p: (p[0], rank[p[1]]))
    counted = ({"program": p, "app": a} | total([r for r in runs if (r["program"], r["app"]) == (p, a)]) for p, a in pairs)
    return [row | {"not_played": len(row["not_played"])} for row in counted]


def main(runs_dir, notes_path, out, *real_dirs):
    """Real sessions give the page their counts only: no id, text or screen."""
    runs = read(runs_dir)
    notes = json.loads(Path(notes_path).read_text())
    about = {s["id"]: s["about"] for s in map(json.loads, (p.read_text() for p in (HERE / "sessions").glob("*.json")))}
    rank = {name: i for i, name in enumerate(notes["apps"])}
    runs = sorted((r for r in runs if r["app"] in rank), key=lambda r: (r["session"], r["program"], rank[r["app"]]))
    first = [r for r in runs if r["time"] == 0]
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    shutil.copy(HERE / "page/index.html", out)
    data = {"notes": notes, "totals": rows(runs, rank), "real": rows([r for d in real_dirs for r in read(d)], rank), "runs": [card(r, about) for r in first]}
    (out / "data.json").write_text(json.dumps(data, ensure_ascii=False))


if __name__ == "__main__":
    main(*sys.argv[1:])
