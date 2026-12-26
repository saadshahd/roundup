"""Plays the newest release of each agent program and rival, and writes one dated file of counts.

usage: nightly.py --out DIR --vendors DIR --app NAME=roundup:PATH [--public-sessions DIR]
       [--program NAME=AGENT:PATH] [--settings nightly.json] [--at-once N]

nightly.json is the owner's:
  skip                    versions never to install: "2.1.358", or "2.1.358+" for it and all after it
  rivals_in_public_data   true lets rivals' counts into DIR/public; until then only DIR/private has them

DIR/private/DATE.json has every count. DIR/public/DATE.json has roundup's, and which program versions are
new since the night before. Generated sessions have a table of their own: they find mistakes and are
never the score. A program given with --program is played as it is, such as agy, whose maker lists no
releases a program can read.
"""

import argparse
import datetime
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import sealed

# name: (module in agents/, npm package, its command)
PROGRAMS = {
    "claude": ("claude_code", "@anthropic-ai/claude-code", "claude"),
    "codex": ("codex", "@openai/codex", "codex"),
    "opencode": ("opencode", "opencode-ai", "opencode"),
    "opencode2": ("opencode2", "@opencode/cli", "opencode"),
}
# name: (its release list, the apps/ modules it plays as). Only rivals that run on Linux.
RIVALS = {"herdr": ("https://herdr.dev/latest.json", {"herdr": "herdr", "herdr with its hooks": "herdr+"})}
OWN = "roundup"
PLAIN = re.compile(r"\d+(\.\d+)+")


def fetch(url):
    request = urllib.request.Request(url, headers={
        "Accept": "application/vnd.npm.install-v1+json, application/json", "User-Agent": "status-bench"})
    with urllib.request.urlopen(request, timeout=60) as answer:
        return answer.read()


def order(version):
    return tuple(map(int, version.split(".")))


def skipped(version, rules):
    return any(order(version) >= order(r[:-1]) if r.endswith("+") else version == r for r in rules)


def newest(versions, latest, rules):
    """The highest release up to the maker's own `latest` that the owner does not hold back."""
    fits = [v for v in versions if PLAIN.fullmatch(v) and order(v) <= order(latest) and not skipped(v, rules)]
    if not fits:
        raise LookupError("no release that may be played")
    return max(fits, key=order)


def newest_program(package, rules, get):
    listed = json.loads(get(f"https://registry.npmjs.org/{package.replace('/', '%2f')}"))
    return newest(listed["versions"], listed["dist-tags"]["latest"], rules)


def install_program(package, command, version, folder):
    path = folder / "node_modules/.bin" / command
    if path.exists():
        return path
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as home:
        env = {k: v for k, v in os.environ.items() if k in ("PATH", "NODE_EXTRA_CA_CERTS") or k.lower().endswith("_proxy")}
        subprocess.run(["npm", "install", "--prefix", str(folder), "--no-audit", "--no-fund", f"{package}@{version}"],
                       env=env | {"HOME": home}, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return path


def newest_rival(url, rules, get):
    """The rival's version with its file for this machine, from a release list like herdr's."""
    listed = json.loads(get(url))
    here = f"linux-{platform.machine()}"
    version = newest(listed["releases"], listed["version"], rules)
    release = listed["releases"][version]
    return version, release["assets"][here], release["sha256"][here]


def install_rival(name, link, digest, folder, get):
    path = folder / name
    if not path.exists():
        data = get(link)
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError("the download is not the file its maker lists")
        folder.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        path.chmod(0o755)
    return path


def discover(settings, vendors, get):
    """Installs what is newest. One maker's outage leaves out only that program, and is written down."""
    programs, rivals, problems = [], [], []
    skip = settings.get("skip", {})
    for name, (agent, package, command) in PROGRAMS.items():
        if not (HERE / f"agents/{agent}.py").exists():
            problems.append(f"{name}: agents/{agent}.py is missing")
            continue
        try:
            version = newest_program(package, skip.get(name, []), get)
            path = install_program(package, command, version, vendors / f"{name}-{version}")
            programs.append((f"{name} {version}", agent, str(path.resolve())))
        except (OSError, LookupError, ValueError, subprocess.CalledProcessError) as err:
            problems.append(f"{name}: {type(err).__name__}")
    for name, (url, plays_as) in RIVALS.items():
        try:
            version, link, digest = newest_rival(url, skip.get(name, []), get)
            path = install_rival(name, link, digest, vendors / f"{name}-{version}", get)
            rivals += [(title, kind, str(path)) for title, kind in plays_as.items()]
        except (OSError, LookupError, ValueError) as err:
            problems.append(f"{name}: {type(err).__name__}")
    return programs, rivals, problems


def before(folder, date):
    """The last night's public file, if there is one."""
    nights = sorted(p for p in folder.glob("*.json") if p.stem < date)
    return json.loads(nights[-1].read_text()) if nights else None


def new_since(last, programs):
    """Versions that did not play the last night. A program's first night is not a new version."""
    known = {} if last is None else {(p["name"], p["version"]) for p in last["programs"].values()}
    names = {name for name, _ in known}
    return [title for title, p in programs.items() if p["name"] in names and (p["name"], p["version"]) not in known]


def table(folder, source, programs, apps, at_once, tmp):
    """One set in every app. Generated and real sessions never share a table."""
    sessions, whole = sealed.load(folder)
    if any((s["source"] == "generated") != (source == "generated") for s in sessions):
        raise SystemExit(f"the {source} set holds sessions of another kind")
    rows = sealed.compare(sessions, programs, apps, at_once, 0 if source == "generated" else sealed.FLOOR, tmp)
    return {"set": whole, "sessions": len(sessions), "score": source != "generated", "rows": rows}


def for_the_public(night, settings):
    if settings.get("rivals_in_public_data") is True:
        return night
    own = {name for name, app in night["apps"].items() if app["kind"] == OWN}
    return night | {
        "apps": {name: app for name, app in night["apps"].items() if name in own},
        "tables": {k: t and t | {"rows": [r for r in t["rows"] if r["app"] in own]} for k, t in night["tables"].items()},
        "problems": [p for p in night["problems"] if p.split(":")[0] not in RIVALS]}


def save(path, night, mode):
    path.parent.mkdir(parents=True, exist_ok=True, mode=mode | (mode >> 2 & 0o111))
    path.touch(mode=mode)
    path.chmod(mode)
    path.write_text(json.dumps(night, indent=1) + "\n")


def main(argv=None, get=fetch):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--vendors", type=Path, required=True)
    parser.add_argument("--app", type=sealed.named, action="append", required=True)
    parser.add_argument("--program", type=sealed.named, action="append", default=[])
    parser.add_argument("--sessions", type=Path, default=HERE / "sessions")
    parser.add_argument("--public-sessions", type=Path)
    parser.add_argument("--settings", type=Path, default=HERE / "nightly.json")
    parser.add_argument("--at-once", type=int, default=2)
    parser.add_argument("--tmp", default="/tmp")
    parser.add_argument("--date", default=datetime.datetime.now(datetime.timezone.utc).date().isoformat())
    args = parser.parse_args(argv)
    if any(kind != OWN for _, kind, _ in args.app):
        parser.error("--app is for roundup; rivals are found by themselves")
    settings = json.loads(args.settings.read_text())
    programs, rivals, problems = discover(settings, args.vendors.resolve(), get)
    programs, apps = programs + args.program, args.app + rivals
    if not programs:
        raise SystemExit(f"no program to play: {'; '.join(problems)}")
    versions = {title: {"name": title.split()[0], "agent": agent} | sealed.version_of(path) for title, agent, path in programs}
    last = before(args.out / "public", args.date)
    public_set = args.public_sessions if args.public_sessions and args.public_sessions.is_dir() else None
    night = {
        "date": args.date, "since": last and last["date"], "new": new_since(last, versions), "programs": versions,
        "apps": {name: {"kind": kind} | sealed.version_of(path) for name, kind, path in apps}, "problems": problems,
        "tables": {
            "generated": table(args.sessions, "generated", programs, apps, args.at_once, args.tmp),
            "public": public_set and table(public_set, "public", programs, apps, args.at_once, args.tmp)}}
    public = for_the_public(night, settings)
    save(args.out / f"private/{args.date}.json", night, 0o600)
    save(args.out / f"public/{args.date}.json", public, 0o644)
    print("new since the last night:", ", ".join(night["new"]) or "nothing" if last else "unknown, this is the first night")
    for name, one in public["tables"].items():
        if one:
            print(f"\n{name} sessions{'' if one['score'] else ', not a score'}\n{sealed.table(one['rows'])}")
    for problem in public["problems"]:
        print("left out:", problem)
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main())
