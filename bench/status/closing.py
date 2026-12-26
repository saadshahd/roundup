"""Labels closing messages: two readings by a program, then the owner settles what they disagree on.

In one folder: pool.jsonl is what to label, readings.jsonl what each reader said, settled.jsonl what the
owner said, labels.jsonl the outcome. Each answer is saved at once, so stopping loses nothing.
"""

import hashlib
import json
import math
import os
import re
import select
import subprocess
import sys
import termios
import tty
from pathlib import Path

HERE = Path(__file__).resolve().parent
BATCH = 20
LONGEST = 3000
READERS = (1, 2)
# No tools, no settings, no saved session: the program only reads the text it is given.
READER = ("claude", "-p", "--safe-mode", "--tools", "", "--strict-mcp-config", "--no-session-persistence")
KEYS = {"a": "asks", "r": "report", "s": "disputed"}
SHOWN = 40
CONTROL = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)|[\x00-\x08\x0b-\x1f\x7f-\x9f]")


class ReaderFailed(Exception):
    pass


def rows(path):
    return [json.loads(line) for line in path.read_text().split("\n") if line] if path.exists() else []


def add(path, made):
    with path.open("a") as out:
        out.write("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in made))


def end_of(text):
    return text if len(text) <= LONGEST else "…" + text[-LONGEST:]


def asking_sentence(text):
    """The last sentence with a question mark, else the last line."""
    lines = [line.strip() for line in text.splitlines() if line.strip()] or [text]
    for line in reversed(lines):
        found = re.findall(r"[^.!?？。]*[?？]", line)
        if found:
            return found[-1].strip()
    return lines[-1]


def left(folder, reader):
    done = {r["id"] for r in rows(folder / "readings.jsonl") if r["reader"] == reader}
    waiting = [r for r in rows(folder / "pool.jsonl") if r["id"] not in done]
    # Each reader gets the messages in another order, so one message never has the same neighbours.
    return sorted(waiting, key=lambda r: hashlib.sha256(f"{reader}{r['id']}".encode()).hexdigest())


def estimate(folder):
    """Calls and rough input tokens the two readings still need."""
    waiting = [left(folder, reader) for reader in READERS]
    calls = sum(math.ceil(len(w) / BATCH) for w in waiting)
    letters = sum(len(end_of(r["text"])) for w in waiting for r in w)
    return calls, (letters + calls * 2500) // 4


def ask_program(batch, cwd):
    listed = json.dumps([{"n": n, "text": end_of(r["text"])} for n, r in enumerate(batch)], ensure_ascii=False)
    prompt = (
        (HERE / "closing-rules.md").read_text()
        + '\nAnswer with only a JSON list, one object per message: {"n": 0, "label": "asks" or "report", "asks": "the '
        + 'sentence, or empty"}.\n\nThe messages:\n' + listed)
    done = subprocess.run(READER, input=prompt, cwd=cwd, capture_output=True, text=True, timeout=900)
    found = re.search(r"\[.*\]", done.stdout, re.S)
    if done.returncode or not found:
        raise ReaderFailed((done.stderr or done.stdout).strip()[:300] or f"exit code {done.returncode}")
    try:
        said = {a["n"]: a for a in json.loads(found[0])}
    except (ValueError, KeyError, TypeError):
        raise ReaderFailed("the answer was no list of labels") from None
    return [
        {"id": r["id"], "label": a.get("label") if a.get("label") in ("asks", "report") else None,
         "asks": a.get("asks") if a.get("asks") and a["asks"] in r["text"] else ""}
        for n, r in enumerate(batch) for a in [said.get(n, {})]]


def read_twice(folder, say=print):
    empty = folder / "empty"
    empty.mkdir(exist_ok=True)
    for reader in READERS:
        waiting = left(folder, reader)
        for at in range(0, len(waiting), BATCH):
            batch = waiting[at:at + BATCH]
            add(folder / "readings.jsonl", [r | {"reader": reader} for r in ask_program(batch, empty)])
            say(f"  reading {reader} of 2: {min(at + BATCH, len(waiting))} of {len(waiting)}")


def verdicts(folder, by_hand):
    """Per message: the label both readers gave, or what each said for the owner to settle."""
    said = {}
    for r in rows(folder / "readings.jsonl") if not by_hand else []:
        said.setdefault(r["id"], {})[r["reader"]] = r
    agreed, open_ones = {}, []
    for message in rows(folder / "pool.jsonl"):
        given = said.get(message["id"], {})
        labels = [given.get(reader, {}).get("label") for reader in READERS]
        if labels[0] and labels[0] == labels[1]:
            quoted = next((g["asks"] for g in given.values() if g["asks"]), "")
            agreed[message["id"]] = (labels[0], quoted)
        else:
            open_ones.append((message, labels))
    return agreed, open_ones


def plain(text):
    """Text safe to print: no colour, no cursor moves."""
    return CONTROL.sub("", text.replace("\r\n", "\n"))


def one_key():
    """One key press, without Enter where a terminal allows it."""
    if not sys.stdin.isatty():
        line = sys.stdin.readline()
        return line.strip()[:1].lower() if line else "q"
    before = termios.tcgetattr(sys.stdin)
    try:
        tty.setcbreak(sys.stdin)
        key = os.read(sys.stdin.fileno(), 1).decode(errors="replace").lower()
        # An arrow key sends several letters; none of them is an answer.
        while key == "\x1b" and select.select([sys.stdin], [], [], 0.05)[0]:
            os.read(sys.stdin.fileno(), 1)
        return key or "q"
    finally:
        termios.tcsetattr(sys.stdin, termios.TCSADRAIN, before)


def show(message, labels, at, of):
    lines = plain(end_of(message["text"])).splitlines()
    print(f"\n{'─' * 72}\n{at} of {of}  ·  {message['agent'].replace('_', ' ')}", end="")
    print("".join(f"  ·  reader {n}: {label or 'no answer'}" for n, label in zip(READERS, labels) if any(labels)))
    print("\n".join((["…"] if len(lines) > SHOWN else []) + lines[-SHOWN:]))
    print("\na asks   r report   s skip   b back   q stop for now", flush=True)


def settle(folder, by_hand):
    """Shows each open message until one key settles it. True when none is left."""
    _, open_ones = verdicts(folder, by_hand)
    settled = {r["id"]: r["label"] for r in rows(folder / "settled.jsonl")}
    at = next((n for n, (m, _) in enumerate(open_ones) if m["id"] not in settled), len(open_ones))
    while at < len(open_ones):
        message, labels = open_ones[at]
        show(message, labels, at + 1, len(open_ones))
        while (key := one_key()) not in (*KEYS, "b", "q"):
            pass
        if key == "q":
            return False
        if key == "b":
            at = max(0, at - 1)
            continue
        add(folder / "settled.jsonl", [{"id": message["id"], "label": KEYS[key]}])
        at += 1
    return True


def write_labels(folder, by_hand):
    agreed, open_ones = verdicts(folder, by_hand)
    settled = {r["id"]: r["label"] for r in rows(folder / "settled.jsonl")}
    quotes = {r["id"]: r["asks"] for r in rows(folder / "readings.jsonl") if r["asks"]}
    made = []
    for message in rows(folder / "pool.jsonl"):
        label, quoted = agreed.get(message["id"], (settled.get(message["id"]), quotes.get(message["id"], "")))
        if label:
            asks = (quoted or asking_sentence(message["text"])) if label == "asks" else ""
            made.append({"id": message["id"], "label": label, "asks": asks})
    (folder / "labels.jsonl").write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in made))
    return {k: sum(r["label"] == k for r in made) for k in ("asks", "report", "disputed")}
