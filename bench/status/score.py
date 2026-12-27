"""Compares an app's marks with the truth of one run. A wrong mark that lasts over a second counts."""

from statistics import median

BOUND = 1.0


def spans(points, end, key):
    ordered = sorted(points, key=lambda p: p["t"])
    ends = [p["t"] for p in ordered[1:]] + [end]
    return [(p["t"], e, p[key], p) for p, e in zip(ordered, ends) if e > p["t"]]


def merged(pieces):
    """Joins pieces that touch, so one stuck mark is one mistake."""
    out = []
    for start, end in sorted(pieces):
        if out and start - out[-1][1] < 0.001:
            out[-1][1] = max(out[-1][1], end)
        else:
            out.append([start, end])
    return out


def overlaps(truth, shown, want_truth, want_mark):
    return merged(
        (max(ts, ms), min(te, me))
        for ts, te, state, _ in truth
        if want_truth(state)
        for ms, me, mark, _ in shown
        if want_mark(mark) and min(te, me) > max(ts, ms)
    )


def score(run):
    truth = spans(run["truth"], run["end"], "state")
    shown = spans(run["marks"], run["end"], "mark")
    zero = truth[0][0] if truth else 0
    waits, dropped = [], []
    for start, end, state, point in truth:
        if state != "needs-you":
            continue
        seen = [max(s, start) for s, e, mark, _ in shown if mark == "needs-you" and s < end and e > start]
        delay = min(seen) - start if seen else None
        verdict = "missed" if delay is None else "late" if delay > BOUND else "right"
        waits.append({"at": start - zero, "for": end - start, "why": point["why"],
                      "delay": delay, "verdict": verdict})
        if seen:
            gone = merged((max(s, start), min(e, end)) for s, e, mark, _ in shown
                          if mark != "needs-you" and s >= min(seen) and s < end)
            hidden = [{"kind": "dropped", "at": s - zero, "for": e - s, "why": point["why"]}
                      for s, e in gone if e - s > BOUND]
            waits[-1]["dropped"] = bool(hidden)
            dropped += hidden

    def wrong(kind, want_truth, want_mark):
        found = overlaps(truth, shown, want_truth, want_mark)
        return [{"kind": kind, "at": s - zero, "for": e - s} for s, e in found if e - s > BOUND]

    mistakes = [
        {"kind": w["verdict"], "at": w["at"], "for": w["for"] if w["delay"] is None else w["delay"],
         "why": w["why"]}
        for w in waits if w["verdict"] != "right"
    ] + dropped
    mistakes += wrong("false alarm", lambda s: s != "needs-you", lambda m: m == "needs-you")
    mistakes += wrong("says done while working", lambda s: s == "working", lambda m: m not in ("working", "needs-you"))
    mistakes += wrong("says working after it stopped", lambda s: s in ("done", "error"), lambda m: m == "working")
    return {"waits": waits, "mistakes": sorted(mistakes, key=lambda m: m["at"])}


def total(runs):
    """The table row for many runs. Runs that left the script are counted apart, never dropped."""
    played = [r for r in runs if not r["failure"] and not r.get("cannot")]
    cannot = [r["session"] for r in runs if r.get("cannot")]
    scored = [score(r) for r in played]
    waits = [w for s in scored for w in s["waits"]]
    delays = [w["delay"] for w in waits if w["delay"] is not None]
    missed = sum(w["verdict"] == "missed" or w.get("dropped", False) for w in waits)
    kinds = [m["kind"] for s in scored for m in s["mistakes"]]
    return {
        "sessions": len(played), "did_not_play": len(runs) - len(played) - len(cannot),
        "not_played": cannot, "waits": len(waits),
        "missed": missed, "late": kinds.count("late"),
        "false_alarms": kinds.count("false alarm"),
        "other": len(kinds) - sum(kinds.count(k) for k in ("missed", "dropped", "late", "false alarm")),
        "delay_middle": median(delays) if delays else None,
        "delay_worst": max(delays) if delays else None,
    }
