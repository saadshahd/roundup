"""Turns real sessions kept by Claude Code, Codex or OpenCode into bench sessions, outside this repo.

  collect.py read --out DIR [--sealed DIR] [--sealed-days 14] [--people] [--most N] PATH...
      Writes transcripts.jsonl, closing.jsonl (each turn's last message with the person's next prompt)
      and pool.jsonl (the closing messages to label, at most N, no person above a fifth).
      With --sealed, the latest days go there instead, and only counts of them are printed.
      With --people, each PATH holds <source>/<person>/ folders.
  collect.py cut DIR [--most 60]
      Cuts DIR/sessions/*.json around waits and turn ends, once DIR/labels.jsonl says what each
      closing message in the pool is: {id, label: asks|report|disputed, asks: the sentence}.

On the owner's Mac:
  python3 -I collect.py read --out ~/bench/building --sealed ~/bench/sealed \\
    ~/.claude/projects ~/.codex/sessions ~/.local/share/opencode
"""

import argparse
import hashlib
import json
import re
import sys
from collections import Counter, defaultdict
from datetime import datetime, timedelta
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import transcripts

LONGEST = {"model": 6.0, "tool": 8.0, "person": 10.0}
PLAY = 60.0
PER_STEP = 0.7
READING = 3.0
TEMPLATE = 4
RUN = 4


def key(*parts):
    return hashlib.sha256("\0".join(map(str, parts)).encode()).hexdigest()[:16]


def save(path, rows):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))


def load(path):
    return [json.loads(line) for line in path.read_text().split("\n") if line]


def settled(events):
    """The session without what led nowhere: a program command (`/clear`) that no reply followed."""
    kept = []
    for at, event in enumerate(events):
        after = next((e["ev"] for e in events[at + 1:] if e["ev"] != "wake"), None)
        if not (event["ev"] == "prompt" and event.get("command") and after != "reply"):
            kept.append(event)
    return kept


def closings(events):
    """Indexes of replies that ended a turn, each with the prompt that followed, if any."""
    found = []
    for at, event in enumerate(events):
        if event["ev"] != "reply" or event["tools"] or not event["text"].strip():
            continue
        after = events[at + 1] if at + 1 < len(events) else None
        if after is None and not event["ends"]:
            continue
        if after is None or after["ev"] == "prompt" or (after["ev"] == "wake" and event["ends"]):
            found.append((at, after["text"] if after and after["ev"] == "prompt" else None))
    return found


def person_in_loop(session):
    """Two typed prompts or more, and one that came after the person had time to read the reply."""
    events = session["events"]
    prompts = {round(e["t"], 1) for e in events if e["ev"] == "prompt"}
    read = any(b["ev"] == "prompt" and a["ev"] in ("reply", "stop") and b["t"] - a["t"] >= READING
               for a, b in zip(events, events[1:]))
    return session["typed"] and len(prompts) >= 2 and read


def opening(session):
    text = next((e["text"] for e in session["events"] if e["ev"] == "prompt"), "")
    return text[:200] if len(text) > 40 else None


def real(sessions):
    """Sessions with a person in the loop. One opening used four times or more is a script's template."""
    openings = Counter((s["person"], opening(s)) for s in sessions)
    return [s for s in sessions if person_in_loop(s)
            and (opening(s) is None or openings[s["person"], opening(s)] < TEMPLATE)]


def without_copies(sessions):
    """A resumed session repeats its past, so each event counts once per person, in the longest copy."""
    kept, seen, taken = [], set(), set()
    for session in sorted(sessions, key=lambda s: -len(s["events"])):
        if session["id"] in taken:
            continue
        taken.add(session["id"])
        said = [(session["person"], e["t"], e["text"]) for e in session["events"] if e["ev"] == "prompt"]
        if said and sum(s in seen for s in said) * 2 > len(said):
            continue
        seen.update(said)
        kept.append(session)
    return kept


def closing_rows(sessions):
    rows, seen = [], set()
    for session in sessions:
        for at, following in closings(session["events"]):
            text = session["events"][at]["text"]
            if (session["person"], text) in seen:
                continue
            seen.add((session["person"], text))
            rows.append({"id": key(session["id"], session["events"][at]["t"]), "source": session["source"],
                         "person": session["person"], "agent": session["agent"], "session": session["id"],
                         "at": at, "text": text, "next": following})
    return rows


def moment(session, at):
    """How much a turn end is worth cutting around: a wait or a stop near it counts most."""
    near = session["events"][max(0, at - 12):at + 3]
    dialogs = sum(bool(t.get("dialog")) for e in near if e["ev"] == "reply" for t in e["tools"])
    return dialogs + sum(e["ev"] == "stop" for e in near)


def cap(most, share, people):
    """The most one person gives: a share of the whole, or all of it when there is only one person."""
    return most if len(people) < 2 else most // share


def pool(rows, sessions, most):
    """A balanced choice: people take turns, each giving a run of neighbouring closing messages."""
    by_id = {s["id"]: s for s in sessions}
    people = defaultdict(list)
    grouped = defaultdict(list)
    for row in rows:
        grouped[row["person"], row["agent"], row["session"]].append(row)
    for (person, agent, session), found in grouped.items():
        runs = [found[i:i + RUN] for i in range(0, len(found), RUN)]
        worth = [max(moment(by_id[session], r["at"]) for r in run) for run in runs]
        ranked = sorted(zip(worth, runs), key=lambda p: (-p[0], key(p[1][0]["id"])))
        people[person] += [(depth, agent == "claude_code", key(run[0]["id"]), run) for depth, (_, run) in enumerate(ranked)]
    for runs in people.values():
        runs.sort(key=lambda r: r[:3])
    chosen, order, fifth = [], sorted(people, key=key), cap(most, 5, people)
    given = Counter()
    while order and len(chosen) < most:
        for person in list(order):
            if not people[person] or given[person] >= fifth:
                order.remove(person)
                continue
            run = people[person].pop(0)[3][:min(fifth - given[person], most - len(chosen))]
            given[person] += len(run)
            chosen += run
    return chosen


def day(t):
    return datetime.fromtimestamp(t).date()


def halves(sessions, days):
    """Building and sealed by day: a session that touches one of the latest days is sealed."""
    last = max(s["events"][-1]["t"] for s in sessions)
    first_sealed = day(last) - timedelta(days=days - 1)
    return ([s for s in sessions if day(s["events"][-1]["t"]) < first_sealed],
            [s for s in sessions if day(s["events"][-1]["t"]) >= first_sealed])


def gather(paths, people):
    if not people:
        return [s | {"source": "own", "person": "owner"} for s in transcripts.read(paths)]
    return [s | {"source": source.name, "person": person.name.lower()}
            for root in paths for source in sorted(p for p in root.iterdir() if p.is_dir())
            for person in sorted(p for p in source.iterdir() if p.is_dir())
            for s in transcripts.read([person])]


def counts(sessions, rows, chosen):
    return {
        "people": len({s["person"] for s in sessions}), "sessions": len(sessions),
        "turns": sum(e["ev"] == "prompt" for s in sessions for e in s["events"]),
        "closing messages": len(rows), "to label": len(chosen),
        "sessions per agent": Counter(s["agent"] for s in sessions),
        "to label per agent": Counter(r["agent"] for r in chosen),
        "waits": Counter(t["dialog"] for s in sessions for e in s["events"] if e["ev"] == "reply"
                         for t in e["tools"] if t.get("dialog")),
        "stops": sum(e["ev"] == "stop" for s in sessions for e in s["events"]),
    }


def outside_repo(path):
    path = path.expanduser().resolve()
    if any((p / ".git").exists() for p in (path, *path.parents)):
        raise SystemExit(f"{path} is inside a repo; real sessions stay outside")
    return path


def write_half(out, sessions, most):
    rows = closing_rows(sessions)
    chosen = pool(rows, sessions, most)
    save(out / "transcripts.jsonl", sessions)
    save(out / "closing.jsonl", rows)
    save(out / "pool.jsonl", chosen)
    return counts(sessions, rows, chosen)


def read(args):
    keep(gather([p.expanduser() for p in args.paths], args.people), args)


def keep(found, args):
    """Writes the sessions with a person in the loop, the latest days apart."""
    out = outside_repo(args.out)
    for session in found:
        session["events"] = settled(session["events"])
    sessions = real(without_copies(found))
    if not sessions:
        raise SystemExit(f"{len(found)} sessions read, none with a person in the loop")
    parts = {out.name: (out, sessions)}
    if args.sealed:
        building, sealed = halves(sessions, args.sealed_days)
        parts = {"building": (out, building), "sealed": (outside_repo(args.sealed), sealed)}
    print(json.dumps({"read": len(found), "with a person": len(sessions)}))
    for name, (folder, half) in parts.items():
        print(name, json.dumps(write_half(folder, half, args.most)))


def capped(value, kind, least=0.3):
    return round(min(max(value, least), LONGEST[kind]), 1)


def typed(text):
    """A prompt as one line that opens no menu: no leading `/ ! # &` and no `@` or `$`."""
    line = re.sub(r"\s+", " ", re.sub(r"[@$`\\]", " ", text)).strip().lstrip("/!#&? ").strip()
    return line[:200].strip() or "go on"


def play_time(steps):
    total = 0.0
    for step in steps:
        model = step.get("model", {})
        total += PER_STEP + step.get("after", 0) + step.get("wait", 0) + step.get("stop", 0) + model.get("seconds", 0)
        total += max([t.get("seconds", 0) for t in model.get("tools", []) if not t.get("background")] or [0])
    return total


def turns(events):
    """The session's events split at each prompt."""
    starts = [i for i, e in enumerate(events) if e["ev"] == "prompt"]
    return [(a, events[a:b]) for a, b in zip(starts, starts[1:] + [len(events)])]


def replies(turn):
    """Each reply of a turn with how long the model took and what came back from its tools."""
    ends = {e["id"]: e for e in turn if e["ev"] == "tool_end"}
    before, found = turn[0]["t"], []
    for at, event in enumerate(turn):
        if event["ev"] == "reply":
            stopped = next((e for e in turn[at + 1:] if e["ev"] in ("reply", "stop", "error")), {})
            found.append({"at": at, "reply": event, "took": event["t"] - before, "ends": ends,
                          "stop": stopped.get("t") if stopped.get("ev") == "stop" else None})
        before = event["t"]
    return found


def tool_step(tool, end, name):
    took = (end or {}).get("t", tool["t"]) - tool["t"]
    if tool.get("dialog") == "question":
        options = [typed(o) for o in tool.get("options") or [] if o][:4]
        return {"tool": "question", "dialog": "question", "question": typed(tool.get("question") or "Which one?"),
                "options": options if len(options) > 1 else ["Yes", "No"]}
    if tool.get("dialog") == "permission":
        return {"tool": "shell", "dialog": "permission", "name": name, "seconds": capped(tool.get("took") or 0.5, "tool")}
    return {"tool": "shell", "seconds": capped(took, "tool", 0.1)}


def reply_steps(item, labels, turn_at, session, number):
    """The steps of one reply and what the person did about it; None when the truth is not known."""
    reply, tools = item["reply"], item["reply"]["tools"]
    model = {"seconds": capped(item["took"], "model")}
    if reply["text"].strip():
        model["text"] = reply["text"]
    asking = next((t for t in tools if t.get("dialog")), None)
    if asking:
        end = item["ends"].get(asking["id"])
        if not end:
            return None
        after = capped(asking.get("waited", end["t"] - asking["t"]), "person", 1.0)
        kind = asking["dialog"]
        denied = end["outcome"] == "denied"
        answer = "deny" if denied else {"plan": "approve", "question": "answer"}.get(kind, "allow")
        if kind == "plan":
            if not asking.get("text"):
                return None
            model |= {"plan": True, "text": asking["text"]}
        else:
            model["tools"] = [tool_step(asking, end, f"n{number}")]
        return [{"model": model}, {"dialog": kind, "answer": answer, "after": after}]
    if tools:
        longest = sorted(tools, key=lambda t: t["t"] - item["ends"].get(t["id"], t)["t"])[:3]
        made = [tool_step(t, item["ends"].get(t["id"]), "") for t in longest]
        if item["stop"]:
            running = capped(item["stop"] - reply["t"], "tool", 1.0)
            made = [made[0] | {"seconds": 30}]
            return [{"model": model | {"tools": made}}, {"wait": running}, {"stop": 0.1}]
        return [{"model": model | {"tools": made}}]
    if item["stop"]:
        return None
    label = labels.get((session["id"], turn_at + item["at"]))
    if not label or label["label"] not in ("asks", "report"):
        return None
    if label["label"] == "asks":
        if not label.get("asks"):
            return None
        model["asks"] = label["asks"]
    return [{"model": model}]


def turn_steps(session, start, turn, labels, number):
    """One turn: its first reply, those around a dialog or a stop, and its last. None when it cannot play."""
    found = replies(turn)
    if not found or any(e["ev"] in ("error", "wake") for e in turn):
        return None
    counted = [i for i, r in enumerate(found) if r["stop"] or any(t.get("dialog") for t in r["reply"]["tools"])]
    last = len(found) - 1
    keep = sorted({0, last, *(counted[-2:]), *(i - 1 for i in counted[-2:] if i)})
    steps = [{"prompt": typed(turn[0]["text"])}]
    for i in keep:
        middle = i not in counted and i != last
        if middle and not found[i]["reply"]["tools"]:
            continue
        made = reply_steps(found[i], labels, start, session, number * 10 + i)
        if made is None:
            return None
        steps += made
        if any(s.get("answer") == "deny" or "stop" in s for s in made) and i != last:
            return None
    ended = "stop" in steps[-1] or steps[-1].get("answer") == "deny" or not found[last]["reply"]["tools"]
    return steps if ended else None


def plans(steps):
    return any(s.get("model", {}).get("plan") for s in steps)


def held_steps(turn, number):
    """A turn up to a dialog the person answered, held while the next tool runs, so no label is needed."""
    found = replies(turn)
    at = next((i for i, r in enumerate(found) if any(t.get("dialog") for t in r["reply"]["tools"])), None)
    if at is None or at + 1 >= len(found) or not found[at + 1]["reply"]["tools"]:
        return None
    if at + 2 < len(found) and any(t.get("dialog") for t in found[at + 1]["reply"]["tools"]):
        return None
    steps = [{"prompt": typed(turn[0]["text"]), "after": 1.0}]
    for item in found[max(0, at - 1):at + 1]:
        made = reply_steps(item, {}, 0, {"id": ""}, number)
        if made is None or "stop" in made[-1] or made[-1].get("answer") == "deny":
            return None
        steps += made
    held = {"seconds": capped(found[at + 1]["took"], "model"), "tools": [{"tool": "shell", "seconds": 30}]}
    if plans(steps):
        steps.insert(0, {"mode": "plan"})
    return steps + [{"model": held}, {"wait": 5.0}]


def cuts(session, labels):
    """Pieces of whole turns, each at most a minute of play."""
    pieces, steps = [], []
    split = turns(session["events"])

    def close():
        nonlocal steps
        if steps:
            pieces.append(steps + [{"wait": LONGEST["person"]}])
        steps = []

    for number, (start, turn) in enumerate(split):
        made = turn_steps(session, start, turn, labels, number)
        if made is None:
            close()
            if held := held_steps(turn, number):
                pieces.append(held)
            continue
        gap = turn[0]["t"] - split[number - 1][1][-1]["t"] if number else 1.0
        made[0]["after"] = capped(gap, "person", 1.0)
        planned = plans(made)
        if planned or play_time(steps + made) + LONGEST["person"] > PLAY:
            close()
        if not steps:
            made[0]["after"] = 1.0
        steps += made
        if planned:
            steps.insert(0, {"mode": "plan"})
            close()
    close()
    return [p for p in pieces if play_time(p) <= PLAY]


def shows(steps):
    """The kinds of moment a piece holds."""
    return ({f"{s['dialog']} {s['answer']}" for s in steps if "dialog" in s}
            | {"stop" for s in steps if "stop" in s}
            | {"closing question" if s["model"].get("asks") else "report" for s in steps
               if "model" in s and not s["model"].get("tools") and not s["model"].get("plan")})


def choose(pieces, most):
    """Agent programs take turns; each gives the person used least and the kinds of moment seen least."""
    left, chosen = sorted(pieces, key=lambda p: p["id"]), []
    people, kinds = Counter(), Counter()
    tenth = max(2, cap(most, 10, {p["person"] for p in pieces}))
    while left and len(chosen) < most:
        for agent in sorted({p["agent"] for p in left}):
            mine = [p for p in left if p["agent"] == agent and people[p["person"]] < tenth]
            if not mine:
                left = [p for p in left if p["agent"] != agent]
                continue
            best = max(mine, key=lambda p: (-people[p["person"]], sum(1 / (1 + kinds[k]) for k in shows(p["steps"]))))
            left.remove(best)
            chosen.append(best)
            people[best["person"]] += 1
            kinds.update(shows(best["steps"]))
    return chosen[:most]


def cut(args):
    folder = outside_repo(args.folder)
    rows = {r["id"]: r for r in load(folder / "pool.jsonl")}
    labels = {(rows[l["id"]]["session"], rows[l["id"]]["at"]): l for l in load(folder / "labels.jsonl") if l["id"] in rows}
    found = [
        {"id": f"{s['agent'].replace('_', '-')}-{key(s['id'], n)[:10]}", "source": s["source"], "person": s["person"],
         "agent": s["agent"], "about": "Cut from a real session.", "steps": steps}
        for s in load(folder / "transcripts.jsonl") if s["timed"] for n, steps in enumerate(cuts(s, labels))]
    chosen = choose(found, args.most)
    out = folder / "sessions"
    out.mkdir(exist_ok=True)
    for old in out.glob("*.json"):
        old.unlink()
    for session in chosen:
        (out / f"{session['id']}.json").write_text(json.dumps(session, indent=1, ensure_ascii=False))
    print(json.dumps({
        "sessions": len(chosen), "people": len({c["person"] for c in chosen}),
        "per agent": Counter(c["agent"] for c in chosen),
        "sessions that show": Counter(k for c in chosen for k in shows(c["steps"])),
        "left over": len(found) - len(chosen),
    }))


def main():
    parser = argparse.ArgumentParser()
    does = parser.add_subparsers(dest="does", required=True)
    one = does.add_parser("read")
    one.add_argument("paths", type=Path, nargs="+")
    one.add_argument("--out", type=Path, required=True)
    one.add_argument("--sealed", type=Path)
    one.add_argument("--sealed-days", type=int, default=14)
    one.add_argument("--people", action="store_true")
    one.add_argument("--most", type=int, default=1500)
    two = does.add_parser("cut")
    two.add_argument("folder", type=Path)
    two.add_argument("--most", type=int, default=60)
    args = parser.parse_args()
    {"read": read, "cut": cut}[args.does](args)


if __name__ == "__main__":
    main()
