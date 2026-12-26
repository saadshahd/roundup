"""Plays every session in every app and prints one row per app.

usage: bench.py --program NAME=AGENT:PATH --app NAME=APP:PATH [--sessions DIR] [--only ID]
       [--times N] [--at-once N] [--film] --out DIR
"""

import argparse
import itertools
import json
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import play
from score import score, total

HERE = Path(__file__).resolve().parent


def named(text):
    name, rest = text.split("=", 1)
    kind, path = rest.split(":", 1)
    return name, kind, path


def one(job):
    session, (program_name, agent, program), (app_name, app, app_bin), time, film = job
    run = play.play(session, agent, program, app, app_bin, film=film)
    return run | {"app": app_name, "program": program_name, "time": time}


def verdict(run):
    if run.get("cannot"):
        return f"not played, because {run['cannot']}"
    wrong = [f"{m['kind']} at {m['at']:.1f} s for {m['for']:.1f} s" for m in run["score"]["mistakes"]]
    return run["failure"] or "; ".join(wrong) or "right"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--program", type=named, action="append", required=True)
    parser.add_argument("--app", type=named, action="append", required=True)
    parser.add_argument("--sessions", type=Path, default=HERE / "sessions")
    parser.add_argument("--only", action="append")
    parser.add_argument("--times", type=int, default=1)
    parser.add_argument("--at-once", type=int, default=4)
    parser.add_argument("--film", action="store_true", help="keep the screens, for generated sessions only")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    sessions = [json.loads(p.read_text()) for p in sorted(args.sessions.glob("*.json"))]
    sessions = [s for s in sessions if not args.only or s["id"] in args.only]
    jobs = list(itertools.product(sessions, args.program, args.app, range(args.times), [args.film]))
    args.out.mkdir(parents=True, exist_ok=True)
    runs = []
    with ProcessPoolExecutor(args.at_once) as pool:
        for run in pool.map(one, jobs):
            run["score"] = score(run)
            runs.append(run)
            name = "-".join((run["session"], run["program"], run["app"], str(run["time"])))
            (args.out / f"{name.replace(' ', '_')}.json").write_text(json.dumps(run))
            print(f"{run['session']:22} {run['program']:16} {run['app']:14}", verdict(run), flush=True)
    print()
    for program, app in itertools.product(args.program, args.app):
        mine = [r for r in runs if (r["program"], r["app"]) == (program[0], app[0])]
        print(program[0], "|", app[0], "|", json.dumps(total(mine)))


if __name__ == "__main__":
    main()
