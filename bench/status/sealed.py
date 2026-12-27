"""Plays a folder of sealed sessions once in every app and writes only counts.

usage: sealed.py SESSIONS --program NAME=AGENT:PATH --app NAME=APP:PATH --out counts.json
       [--at-once N] [--again REASON]

What leaves: per app and agent program the number of sessions, waits and mistakes, and the middle and
worst delay. What never does: a session's id, text, screen, time or own result. A row of fewer than
five sessions says too much about each, so its counts are withheld.

Each run adds one line to SESSIONS.ledger.jsonl, before it plays: the date, a hash of the session set,
and the app and program versions. A second run of a set with the same app version needs --again REASON.

A session that does not play is tried twice more. If it still does not play in one app, it is left out
for every app, so all apps are counted on the same sessions.
"""

import argparse
import datetime
import fcntl
import hashlib
import json
import os
import re
import resource
import shutil
import signal
import subprocess
import sys
import tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from statistics import median

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

FLOOR = 5
GOES = 3
LONGEST_PLAY = 600
KINDS = {"missed": "missed", "late": "late", "false alarm": "false_alarms"}
COUNTS = ("waits", "missed", "late", "false_alarms", "other")
RESULT = {"played", "cannot", "delays", *COUNTS}


class Refused(Exception):
    """A reason written here, safe to print."""


def named(text):
    name, rest = text.split("=", 1)
    kind, path = rest.split(":", 1)
    return name, kind, str(Path(path).expanduser().resolve())


def counted(run):
    """One run as numbers. This is all that leaves the process that played it."""
    from score import score

    played = not run["failure"] and not run.get("cannot")
    scored = score(run) if played else {"waits": [], "mistakes": []}
    kinds = Counter(KINDS.get(m["kind"], "other") for m in scored["mistakes"])
    return {
        "played": played, "cannot": bool(run.get("cannot")), "waits": len(scored["waits"]),
        "delays": [w["delay"] for w in scored["waits"] if w["delay"] is not None],
        **{kind: kinds[kind] for kind in COUNTS if kind != "waits"},
    }


def hush():
    """Sends all this process and its programs print to nowhere; returns the one way out."""
    out = os.fdopen(os.dup(1), "w")
    nowhere = os.open(os.devnull, os.O_WRONLY)
    os.dup2(nowhere, 1)
    os.dup2(nowhere, 2)
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    return out


def play_one():
    out = hush()
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    job = json.load(sys.stdin)
    try:
        import play

        run = play.play(job["session"], job["agent"], job["program"], job["app"], job["app_bin"])
        result = counted(run)
    except Exception:
        os._exit(1)
    out.write(json.dumps(result))
    out.flush()
    os._exit(0)


def only_numbers(text):
    """The result of one play, or None when it is anything but the expected numbers."""
    try:
        result = json.loads(text)
        numbers = [result[k] for k in COUNTS] + result["delays"]
        fits = set(result) == RESULT and all(type(n) in (int, float) for n in numbers)
        return result if fits and all(type(result[k]) is bool for k in ("played", "cannot")) else None
    except (ValueError, KeyError, TypeError):
        return None


def alive(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        pass
    return True


def end_left(work):
    """Ends the programs a killed play left running: each has the work folder in its environment."""
    listed = subprocess.run(["ps", "axeww", "-o", "pid=,args="], capture_output=True, text=True).stdout
    for line in listed.splitlines():
        if str(work) in line and int(line.split()[0]) != os.getpid():
            try:
                os.kill(int(line.split()[0]), signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                pass


class Work:
    """A folder only this user can read, for all a play writes. Gone at the end, or at the next run's start."""

    def __init__(self, base):
        for old in Path(base).glob("sl*-*"):
            pid = re.match(r"sl(\d+)-", old.name)
            if pid and old.lstat().st_uid == os.getuid() and not alive(int(pid[1])):
                end_left(old.resolve())
                shutil.rmtree(old, ignore_errors=True)
        self.path = Path(tempfile.mkdtemp(prefix=f"sl{os.getpid()}-", dir=base)).resolve()
        self.playing, self.over = set(), False
        self.env = {k: os.environ[k] for k in ("PATH", "LANG", "HOME") if k in os.environ} | {
            "BENCH_TMP": str(self.path), "TMPDIR": str(self.path),
            "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}

    def __enter__(self):
        self.before = {s: signal.signal(s, self.stop) for s in (signal.SIGTERM, signal.SIGHUP)}
        return self

    def stop(self, *_):
        raise KeyboardInterrupt

    def __exit__(self, *_):
        self.over = True
        for child in list(self.playing):
            child.terminate()
        for child in list(self.playing):
            try:
                child.wait(20)
            except subprocess.TimeoutExpired:
                child.kill()
        end_left(self.path)
        for _ in range(3):
            shutil.rmtree(self.path, ignore_errors=True)
        for name, handler in self.before.items():
            signal.signal(name, handler)

    def play(self, job):
        if self.over:
            return None
        child = subprocess.Popen(
            [sys.executable, "-I", str(HERE / "sealed.py"), "--play-one"], env=self.env, cwd=self.path,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            text=True, start_new_session=True)
        self.playing.add(child)
        try:
            text, _ = child.communicate(json.dumps(job), timeout=LONGEST_PLAY)
        except (subprocess.TimeoutExpired, BrokenPipeError):
            child.kill()
            child.wait()
            text = ""
        self.playing.discard(child)
        return only_numbers(text)


def settled(work, job):
    """One session in one app, tried again while it does not play."""
    for _ in range(GOES):
        result = work.play(job)
        if result and (result["played"] or result["cannot"]):
            return result
    return None


def row(program, app, mine, together, floor):
    """The counts of one app over the sessions that played in every app."""
    kept = [mine[n] for n in together]
    delays = [d for r in kept for d in r["delays"]]
    counts = {k: sum(r[k] for r in kept) for k in COUNTS} | {
        "delay_middle": round(median(delays), 2) if delays else None,
        "delay_worst": round(max(delays), 2) if delays else None}
    if len(kept) < floor:
        counts = {k: None for k in counts}
    return {
        "program": program, "app": app, "sessions": len(kept), **counts,
        "did_not_play": sum(not (r and r["played"]) for r in mine.values()),
        "left_out_for_all": len(mine) - len(kept)}


def compare(sessions, programs, apps, at_once=2, floor=0, base="/tmp", say=lambda done, of: None):
    """Rows of counts, one per program and app. A session plays in the programs of its own agent."""
    jobs = [(program[0], n, app[0], {
        "session": session, "agent": program[1], "program": program[2], "app": app[1], "app_bin": app[2]})
        for program in programs for n, session in enumerate(sessions)
        if session.get("agent", program[1]) in (program[1], program[1].rstrip("0123456789")) for app in apps]
    results = {}
    with Work(base) as work, ThreadPoolExecutor(at_once) as pool:
        try:
            for at, (job, result) in enumerate(zip(jobs, pool.map(lambda j: settled(work, j[3]), jobs)), 1):
                results[job[:3]] = result
                say(at, len(jobs))
        except BaseException:
            work.over = True
            pool.shutdown(wait=False, cancel_futures=True)
            for child in list(work.playing):
                child.terminate()
            raise
    rows = []
    for program, *_ in programs:
        mine = {app[0]: {n: r for (p, n, a), r in results.items() if (p, a) == (program, app[0])} for app in apps}
        together = [n for n in mine[apps[0][0]] if all(m[n] and m[n]["played"] for m in mine.values())]
        rows += [row(program, app[0], mine[app[0]], together, floor) for app in apps]
    return rows


def version_of(path):
    """What a program says of its version, and a hash of what runs: builds can share a version."""
    path = Path(path)
    if not path.exists():
        raise Refused(f"nothing at {path}")
    files = [path / n for n in ("rup", "rupd", "herdr-core") if (path / n).is_file()] if path.is_dir() else [path]
    if not files:
        raise Refused(f"no program in {path}")
    digest = hashlib.sha256()
    for file in files:
        digest.update(hashlib.sha256(file.read_bytes()).digest())
    with tempfile.TemporaryDirectory() as home:
        env = {"HOME": home, "PATH": os.environ.get("PATH", "")}
        try:
            said = subprocess.run([str(files[0]), "--version"], env=env, cwd=home, stdin=subprocess.DEVNULL,
                                  capture_output=True, text=True, timeout=60).stdout
        except (OSError, subprocess.TimeoutExpired):
            said = ""
    found = re.search(r"\d+(\.\d+)+(-[\w.]{1,20})?", said)
    return {"version": found[0] if found else "unknown", "build": digest.hexdigest()[:12]}


def load(folder):
    """The sessions and a hash of the set, the same whatever the files are called."""
    files = sorted(Path(folder).glob("*.json"))
    whole = [f.read_bytes() for f in files]
    try:
        sessions = [json.loads(w) for w in whole]
        if not all({"id", "source", "steps"} <= set(s) for s in sessions):
            raise ValueError
    except (ValueError, TypeError):
        raise Refused("a file there is no bench session") from None
    if not sessions:
        raise Refused("no sessions there")
    marks = sorted(hashlib.sha256(w).hexdigest() for w in whole)
    return sessions, hashlib.sha256("".join(marks).encode()).hexdigest()[:16]


def same_app(one, other):
    known = one["version"] not in ("unknown", "0.0.0")
    return one["kind"] == other["kind"] and (
        one["build"] == other["build"] or (known and one["version"] == other["version"]))


def enter(ledger, line):
    """Adds the line, unless this set already ran with one of these app versions and no reason is given."""
    with ledger.open("a+") as book:
        fcntl.flock(book, fcntl.LOCK_EX)
        book.seek(0)
        past = [json.loads(text) for text in book if text.strip()]
        ran = [name for name, app in line["apps"].items() for old in past
               if old["set"] == line["set"] and any(same_app(app, o) for o in old["apps"].values())]
        if ran and not line["again"]:
            raise Refused(f"this set already ran with {', '.join(sorted(set(ran)))} at this version; "
                          "to run it again, say why with --again REASON")
        book.write(json.dumps(line) + "\n")


def table(rows):
    heads = ("program", "app", "sessions", "waits", "missed", "late", "false_alarms", "other",
             "delay_middle", "delay_worst", "did_not_play", "left_out_for_all")
    lines = [[h.replace("_", " ") for h in heads]] + [["-" if r[h] is None else str(r[h]) for h in heads] for r in rows]
    widths = [max(len(line[i]) for line in lines) for i in range(len(heads))]
    return "\n".join("  ".join(cell.ljust(w) for cell, w in zip(line, widths)).rstrip() for line in lines)


def run(folder, programs, apps, out, at_once=2, again=None, base="/tmp"):
    if again is not None and not again.strip():
        raise Refused("--again needs a reason")
    folder = Path(folder).expanduser().resolve()
    sessions, whole = load(folder)
    line = {
        "date": datetime.date.today().isoformat(), "set": whole, "sessions": len(sessions),
        "apps": {name: {"kind": kind} | version_of(path) for name, kind, path in apps},
        "programs": {name: {"agent": agent} | version_of(path) for name, agent, path in programs},
        "again": again}
    out = Path(out).expanduser()
    out.parent.mkdir(parents=True, exist_ok=True)
    enter(folder.with_name(folder.name + ".ledger.jsonl"), line)
    tenth = lambda done, of: done * 10 // of > (done - 1) * 10 // of and print(f"{done} of {of} plays", flush=True)
    rows = compare(sessions, programs, apps, at_once, FLOOR, base, tenth)
    out.write_text(json.dumps(line | {"rows": rows}, indent=1) + "\n")
    print(table(rows))
    if any(r["waits"] is None for r in rows):
        print(f"- : withheld, fewer than {FLOOR} sessions played in every app")
    return rows


def main():
    """An error is told by its type and line alone: its own words could hold a session's text."""
    if sys.argv[1:] == ["--play-one"]:
        play_one()
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("sessions")
    parser.add_argument("--program", type=named, action="append", required=True)
    parser.add_argument("--app", type=named, action="append", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--at-once", type=int, default=2)
    parser.add_argument("--again")
    parser.add_argument("--tmp", default="/tmp", help="where the work folder goes; keep it short")
    args = parser.parse_args()
    try:
        run(args.sessions, args.program, args.app, args.out, args.at_once, args.again, args.tmp)
    except Refused as why:
        raise SystemExit(f"not run: {why}")
    except KeyboardInterrupt:
        raise SystemExit("stopped; the ledger keeps the line, so the next run needs --again")
    except Exception as err:
        at = err.__traceback__
        while at.tb_next and at.tb_next.tb_frame.f_code.co_filename == __file__:
            at = at.tb_next
        raise SystemExit(f"stopped: {type(err).__name__} at sealed.py line {at.tb_lineno}") from None


if __name__ == "__main__":
    main()
