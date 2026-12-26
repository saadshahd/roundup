"""Scores Status marks on your own sessions. Everything stays on this computer.

    python3 -I bench/status/own_sessions.py

What it does, asking you before each step:

1. Lists the projects in which you used Claude Code, Codex or OpenCode. You say which to leave out.
2. Copies the sessions of the others into ~/roundup-bench, a folder only your user can open.
   The latest 14 days are sealed: they are only for the score. The older ones are for building.
3. Finds which closing messages ask you something. Either two readings by your own `claude -p`, which
   spends your usage (it tells you how many calls first), or you label them by hand. You settle what
   the readings disagree on, one key each. You can stop and start again at any time.
4. Plays the sealed sessions in each app against a pretend model, and prints a table of counts.

What it reads: ~/.claude/projects, ~/.codex/sessions, ~/.codex/archived_sessions and OpenCode's
database in ~/.local/share/opencode. It opens no other file there, and changes none of them.
What it sends: nothing, unless you choose `claude -p` in step 3. Then the end of each closing message
goes to that program, as if you had pasted it. Step 4 uses no sign-in and spends nothing.

Delete ~/roundup-bench and everything it made is gone. A backup program such as Time Machine copies
that folder like any other.

Options: --folder DIR  --app NAME=APP:PATH  --program NAME=AGENT:PATH  (the last two may repeat)
"""

import argparse
import contextlib
import datetime
import io
import json
import os
import shutil
import sqlite3
import sys
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import closing
import collect
import sealed
import transcripts

DAYS = 14
HALVES = ("sealed", "building")
MOST_MESSAGES = 300
MOST_SESSIONS = 60
AT_ONCE = 2


def ask(question, allowed=None):
    while True:
        print(question, end=" ", flush=True)
        line = sys.stdin.readline()
        if not line:
            raise SystemExit("\nstopped")
        answer = line.strip().lower()
        if allowed is None or answer in allowed:
            return answer


def agrees(question):
    return ask(f"{question} [y/n]", ("y", "yes", "n", "no")).startswith("y")


def usual_folders():
    home = Path.home()
    claude = Path(os.environ.get("CLAUDE_CONFIG_DIR") or home / ".claude")
    codex = Path(os.environ.get("CODEX_HOME") or home / ".codex")
    data = Path(os.environ.get("XDG_DATA_HOME") or home / ".local/share") / "opencode"
    return {"claude": [claude / "projects"], "codex": [codex / "sessions", codex / "archived_sessions"],
            "opencode": [data / "opencode.db", data / "storage"]}


def folder_of(path):
    """The project a transcript says it ran in, from its first lines."""
    for _, row in zip(range(40), transcripts.json_lines(path)):
        payload = row.get("payload") if isinstance(row.get("payload"), dict) else {}
        found = row.get("cwd") or payload.get("cwd")
        if found:
            return str(found)
    return None


def projects(folders):
    """Where each session is: {project: {"files": [...], "opencode": {session ids}}}."""
    found = defaultdict(lambda: {"files": [], "opencode": set()})
    unnamed = "(no project named)"
    logs = [p for root in folders["claude"] for p in root.glob("*/*.jsonl")]
    logs += [p for root in folders["codex"] for p in root.rglob("*.jsonl")]
    for path in sorted(logs):
        found[folder_of(path) or unnamed]["files"].append(path)
    database, storage = folders["opencode"]
    if database.is_file():
        with contextlib.closing(sqlite3.connect(f"{database.as_uri()}?mode=ro", uri=True)) as db:
            columns = {row[1] for row in db.execute("pragma table_info(session)")}
            place = "directory" if "directory" in columns else "null"
            for ident, where in db.execute(f"select id, {place} from session"):
                found[where or unnamed]["opencode"].add(ident)
    for path in sorted((storage / "session").glob("*/ses_*.json")):
        info = json.loads(path.read_text())
        found[info.get("directory") or unnamed]["opencode"].add(info["id"])
    return dict(found)


def numbers(text, most):
    """`2 5-7` as {2, 5, 6, 7}, or None when it is something else."""
    picked = set()
    for part in text.replace(",", " ").split():
        first, _, last = part.partition("-")
        if not first.isdigit() or not (last or first).isdigit():
            return None
        picked |= set(range(int(first), int(last or first) + 1))
    return picked if all(1 <= n <= most for n in picked) else None


def leave_out(found):
    names = sorted(found, key=lambda n: (-len(found[n]["files"]) - len(found[n]["opencode"]), n))
    print("\nSessions per project:")
    for at, name in enumerate(names, 1):
        print(f"{at:4}  {len(found[name]['files']) + len(found[name]['opencode']):5}  {closing.plain(name)}")
    while (picked := numbers(ask("\nNumbers to leave out, such as `2 5-7`, or Enter for none:"), len(names))) is None:
        print("Numbers from that list only.")
    return [names[n - 1] for n in sorted(picked)]


def read_sessions(found, left_out, folders):
    """The sessions of the projects left in. OpenCode keeps all in one place, so its others are dropped here."""
    files = [f for name, held in found.items() if name not in left_out for f in held["files"]]
    kept = {i for name, held in found.items() if name not in left_out for i in held["opencode"]}
    places = [p for p in folders["opencode"] if kept and p.exists()]
    sessions = transcripts.read(files)
    sessions += [s for s in transcripts.read(places) if s["id"] in kept]
    return [s | {"source": "own", "person": "owner"} for s in sessions]


def take(folder):
    """Steps 1 and 2: nothing is read before the first yes."""
    folders = usual_folders()
    there = [p for places in folders.values() for p in places if p.exists()]
    if not there:
        raise SystemExit("none of the usual folders is on this computer")
    print("\nTo list your projects it reads the first lines of each session in:")
    print("\n".join(f"  {p}" for p in there))
    if not agrees("Read them?"):
        raise SystemExit("nothing was read")
    found = projects(folders)
    if not found:
        raise SystemExit("no sessions there")
    out = leave_out(found)
    total = sum(len(h["files"]) + len(h["opencode"]) for n, h in found.items() if n not in out)
    print(f"\nIt will now read {total} sessions and copy those with a person in the loop to {folder}.")
    if not agrees("Go on?"):
        raise SystemExit("nothing was copied")
    work = folder / "unfinished"
    shutil.rmtree(work, ignore_errors=True)
    with contextlib.redirect_stdout(io.StringIO()):
        collect.keep(read_sessions(found, out, folders), argparse.Namespace(
            out=work / "building", sealed=work / "sealed", sealed_days=DAYS, most=MOST_MESSAGES))
    for half in HALVES:
        shutil.rmtree(folder / half, ignore_errors=True)
        (work / half).rename(folder / half)
        print(f"  {half}: {len(closing.rows(folder / half / 'transcripts.jsonl'))} sessions")
    work.rmdir()


def choose_readers(folder, half):
    """Step 3's choice, asked once per half and kept."""
    path = folder / half / "readers.json"
    if path.exists():
        return json.loads(path.read_text())
    many = len(closing.rows(folder / half / "pool.jsonl"))
    if not many:
        return "none"
    calls, tokens = closing.estimate(folder / half)
    print(f"\nThe {half} half has {many} closing messages to label.")
    print(f"  1  two readings by your own `claude -p`: about {calls} calls that read about {tokens // 1000 + 1} thousand")
    print("     tokens in all, from your usage; then you settle the disagreements")
    print(f"  2  by hand: {many} messages, one key each")
    print("  3  not now")
    choice = {"1": "claude", "2": "hand", "3": "later"}[ask("Which?", ("1", "2", "3"))]
    if choice == "claude" and not shutil.which("claude"):
        print("There is no `claude` on your PATH.")
        return "later"
    if choice != "later":
        path.write_text(json.dumps(choice))
    return choice


def label(folder, half):
    """Step 3 for one half. True when its sessions are ready."""
    here = folder / half
    if (here / "ready").exists():
        return True
    readers = choose_readers(folder, half)
    if readers in ("later", "none"):
        return False
    if readers == "claude":
        try:
            closing.read_twice(here)
        except closing.ReaderFailed as err:
            print(f"`claude -p` stopped: {err}\nWhat it read is kept. Run this again to go on, or delete "
                  f"{here / 'readers.json'} to choose again.")
            return False
    if not closing.settle(here, readers == "hand"):
        print("\nKept. Run this again to go on.")
        return False
    print(f"\n{half}: {json.dumps(closing.write_labels(here, readers == 'hand'))}")
    with contextlib.redirect_stdout(io.StringIO()):
        collect.cut(argparse.Namespace(folder=here, most=MOST_SESSIONS))
    (here / "ready").touch()
    print(f"{len(list((here / 'sessions').glob('*.json')))} sessions cut to play, each a minute at most")
    return True


def usual_apps():
    places = (HERE.parents[1] / "target/release", Path("/Applications/roundup.app/Contents/MacOS"))
    own = next((p for p in places if (p / "rupd").is_file()), None)
    herdr = shutil.which("herdr")
    return ([("roundup", "roundup", str(own))] if own else []) + ([("herdr", "herdr", herdr)] if herdr else [])


def usual_programs(agents):
    found = []
    for agent in sorted(agents):
        path = shutil.which(agent.split("_")[0])
        if path and (HERE / f"agents/{agent}.py").exists():
            found.append((agent.replace("_", " "), agent, str(Path(path).resolve())))
    return found


def missing():
    lacks = [name for name in ("node", "git") if not shutil.which(name)]
    if not (HERE.parents[1] / "node_modules/@copilotkit/aimock").exists():
        lacks.append("roundup's packages (run `pnpm install` in its folder)")
    return lacks


def score(folder, apps, programs):
    sessions = folder / "sealed/sessions"
    agents = Counter(json.loads(p.read_text())["agent"] for p in sessions.glob("*.json"))
    if not agents:
        print("\nNo sealed session can be played, so there is no score.")
        return
    apps, programs = apps or usual_apps(), programs or usual_programs(agents)
    lacks = missing() + ([] if apps else ["an app: build roundup with `cargo build --release -p rupd -p rup`"])
    lacks += [] if programs else [f"an agent program: {', '.join(agents)}"]
    if lacks:
        print(f"\nTo play them it still needs {'; '.join(lacks)}. Then run this again.")
        return
    with_program = [a for _, agent, _ in programs for a in {agent, agent.rstrip("0123456789")}]
    plays = sum(agents[a] for a in with_program) * len(apps)
    alone = {a: n for a, n in agents.items() if a not in with_program}
    if alone:
        print(f"\nNo program was found for {', '.join(alone)}: {sum(alone.values())} sealed sessions will not be played.")
    print(f"\nIt will play {sum(agents.values()) - sum(alone.values())} sealed sessions in {', '.join(a[0] for a in apps)} "
          f"with {', '.join(p[0] for p in programs)}: about {plays // AT_ONCE + 1} minutes.")
    print("Leave the computer awake and idle. Only counts are kept.")
    if not agrees("Play them now?"):
        print("Run this again when you want the score.")
        return
    out = folder / f"results/{datetime.date.today().isoformat()}.json"
    try:
        sealed.run(sessions, programs, apps, out, AT_ONCE)
    except sealed.Refused as why:
        print(f"\nNot played: {why}, with\n  python3 -I {HERE / 'sealed.py'} {sessions} …")
        return
    print(f"\nThe counts are in {out}; share that file or keep it. The sessions never leave {folder}.")


def private(folder):
    folder = collect.outside_repo(folder)
    os.umask(0o077)
    folder.mkdir(parents=True, exist_ok=True)
    if folder.stat().st_uid != os.getuid():
        raise SystemExit(f"{folder} belongs to somebody else")
    folder.chmod(0o700)
    return folder


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--folder", type=Path, default=Path("~/roundup-bench"))
    parser.add_argument("--app", type=sealed.named, action="append")
    parser.add_argument("--program", type=sealed.named, action="append")
    args = parser.parse_args()
    print(__doc__.split("\nOptions:")[0])
    folder = private(args.folder)
    if not all((folder / half).exists() for half in HALVES):
        take(folder)
    ready = [half for half in HALVES if label(folder, half)]
    if "sealed" in ready:
        score(folder, args.app, args.program)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        raise SystemExit("\nstopped; run it again to go on")
