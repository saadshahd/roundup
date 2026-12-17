#!/usr/bin/env python3
"""DF7078d-f: `just promote <dev version>` ships the Stable bundle of that Dev build to the alpha feed, unchanged."""
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

import feed as feeds


def artifacts(name=None):
    args = ["api", "-X", "GET", "repos/{owner}/{repo}/actions/artifacts", "-f", "per_page=100"]
    if name:
        args += ["-f", f"name={name}"]
    return [a for a in json.loads(feeds.gh(*args))["artifacts"] if not a.get("expired")]


def release_exists(tag):
    return subprocess.run(["gh", "api", f"repos/{{owner}}/{{repo}}/releases/tags/{tag}"], capture_output=True).returncode == 0


def fetch(run_id, name, folder):
    feeds.gh("run", "download", str(run_id), "-n", name, "-D", str(folder))
    return feeds.bundle_files(folder)


def read_back(tag, folder):
    feeds.gh("release", "download", tag, "-D", str(folder), "--clobber")
    return feeds.bundle_files(folder)


def symbols_dir():
    return pathlib.Path(os.environ.get("ROUNDUP_SYMBOLS") or pathlib.Path.home() / ".roundup" / "symbols")


def keep_symbols(folder):
    """HD8493e: the symbol file of each shipped rupd, named by its build UUID, kept outside the App bundle."""
    kept = []
    for archive in sorted(pathlib.Path(folder).glob("rupd-*.dSYM.tar.gz")):
        found = re.fullmatch(r"rupd-([0-9A-F]{8}(?:-[0-9A-F]{4}){3}-[0-9A-F]{12})\.dSYM\.tar\.gz", archive.name)
        if found:
            symbols_dir().mkdir(parents=True, exist_ok=True)
            shutil.copyfile(archive, symbols_dir() / f"{found.group(1)}.dSYM.tar.gz")
            kept.append(found.group(1))
    if not kept:
        print("no rupd symbol file in the artifact: a sample of this build cannot be symbolized", file=sys.stderr)
    return kept


def data_schema():
    """U10408f: how many migrations the checkout's Project database has, the head's ten and each added file."""
    return 10 + len(list((pathlib.Path(__file__).resolve().parents[2] / "crates/storage/migrations/project").glob("*.sql")))


def build_sha(repo, n, published):
    """U10408h: the commit `check.yml` run number `n` built, found among the runs created before the release was published."""
    for page in range(1, 11):
        runs = json.loads(feeds.gh("api", "-X", "GET", f"repos/{repo}/actions/workflows/check.yml/runs", "-f", f"created=<{published}", "-f", "per_page=100", "-f", f"page={page}"))["workflow_runs"]
        for run in runs:
            if run["run_number"] == n:
                return run["head_sha"]
        if not runs or min(run["run_number"] for run in runs) < n:
            return None
    return None


def schema_at(repo, sha):
    """U10408h: the migration count of the build at `sha`; 0, which the App refuses, when it cannot be read."""
    listed = subprocess.run(["gh", "api", f"repos/{repo}/contents/crates/storage/migrations/project?ref={sha}"], capture_output=True, text=True)
    if listed.returncode != 0:
        return 0
    return 10 + len([f for f in json.loads(listed.stdout) if f["name"].endswith(".sql")])


def write_alpha(version, repo, tag, bundle, sig):
    if not release_exists("alpha"):
        feeds.gh("release", "create", "alpha", "--title", "alpha", "--notes", "The alpha feed: latest.json names the promoted build.", "--prerelease")
    with tempfile.TemporaryDirectory() as work:
        latest = pathlib.Path(work) / "latest.json"
        feeds.write_feed(latest, version, repo, tag, bundle, sig)
        feeds.gh("release", "upload", "alpha", str(latest), "--clobber")
        feeds.gh("release", "upload", tag, str(latest), "--clobber")
    write_versions(repo, version, data_schema())


def alpha_releases():
    return [
        (found, release)
        for release in json.loads(feeds.gh("release", "list", "--json", "tagName,publishedAt", "--limit", "1000"))
        if (found := re.fullmatch(r"v(0\.1\.0-alpha\.([1-9][0-9]*))", release["tagName"]))
    ]


def write_versions(repo, current, schema):
    """U10408a: `versions.json` on the alpha release lists every alpha release, newest first, each with its own signed
    `latest.json` (written here for a release that has none). A version's schema is kept from the last file; one never
    recorded or recorded 0 is read from the commit its build ran on (U10408h), 0 when that is gone."""
    with tempfile.TemporaryDirectory() as work:
        work = pathlib.Path(work)
        feeds.gh("release", "download", "alpha", "-p", "versions.json", "-D", str(work / "last"), "--clobber", check=False)
        last = work / "last" / "versions.json"
        known = {e["version"]: e["schema"] for e in json.loads(last.read_text())} if last.is_file() else {}
        entries = []
        for found, release in alpha_releases():
            version, tag = found.group(1), release["tagName"]
            names = [a["name"] for a in json.loads(feeds.gh("release", "view", tag, "--json", "assets"))["assets"]]
            if tag != f"v{current}" and "latest.json" not in names:
                bundle, sig = read_back(tag, work / tag)
                feeds.write_feed(work / tag / "latest.json", version, repo, tag, bundle, sig)
                feeds.gh("release", "upload", tag, str(work / tag / "latest.json"))
                names.append(bundle.name)
            archive = next(n for n in names if n.endswith(".app.tar.gz"))
            entries.append({
                "n": int(found.group(2)),
                "version": version,
                "date": release["publishedAt"],
                "url": feeds.asset_url(repo, tag, archive),
                "feed": feeds.asset_url(repo, tag, "latest.json"),
                "schema": schema if version == current else known.get(version) or schema_of(repo, int(found.group(2)), release["publishedAt"]),
            })
        entries.sort(key=lambda e: -e["n"])
        out = work / "versions.json"
        out.write_text(json.dumps([{k: v for k, v in e.items() if k != "n"} for e in entries], indent=2) + "\n")
        feeds.gh("release", "upload", "alpha", str(out), "--clobber")


def schema_of(repo, n, published):
    sha = build_sha(repo, n, published)
    return schema_at(repo, sha) if sha else 0


def backfill():
    """U10408h: `versions.json` lists every alpha release that exists, with no promote; a file already naming them all stays."""
    repo = feeds.gh("repo", "view", "--json", "nameWithOwner", "--jq", ".nameWithOwner").strip()
    with tempfile.TemporaryDirectory() as work:
        feeds.gh("release", "download", "alpha", "-p", "versions.json", "-D", work, "--clobber", check=False)
        last = pathlib.Path(work) / "versions.json"
        listed = {e["version"] for e in json.loads(last.read_text())} if last.is_file() else None
    if listed != {found.group(1) for found, _ in alpha_releases()}:
        write_versions(repo, None, 0)


def missing_artifact(dev):
    newest = artifacts()
    newest = max((a["name"] for a in newest if a["name"].startswith("stable-")), key=lambda s: int(s.rsplit(".", 1)[1]), default="none")
    print(f"no artifact stable-{dev}: it was never pushed, was red, failed before its Dev upload or expired; the newest is {newest}", file=sys.stderr)
    return 3


def read_feed_version(tag):
    with tempfile.TemporaryDirectory() as work:
        res = subprocess.run(
            ["gh", "release", "download", tag, "-p", "latest.json", "-D", work, "--clobber"],
            capture_output=True, text=True,
        )
        path = pathlib.Path(work) / "latest.json"
        if res.returncode != 0 or not path.is_file():
            return None
        try:
            return json.loads(path.read_text()).get("version")
        except (ValueError, AttributeError):
            return None


def run_soak(seconds=None):
    soak_cmd = os.environ.get("ROUNDUP_SOAK")
    cmd = [soak_cmd] if soak_cmd else [sys.executable, str(pathlib.Path(__file__).with_name("soak.py"))]
    if seconds is not None:
        cmd += ["--seconds", str(seconds)]
    return subprocess.run(cmd).returncode


def promote_version(dev, n, found=None):
    version, tag = f"0.1.0-alpha.{n}", f"v0.1.0-alpha.{n}"
    if found is None:
        found = artifacts(f"stable-{dev}")
    if not found and not release_exists(tag):
        return missing_artifact(dev)
    repo = feeds.gh("repo", "view", "--json", "nameWithOwner", "--jq", ".nameWithOwner").strip()
    with tempfile.TemporaryDirectory() as work:
        work = pathlib.Path(work)
        source = fetch(found[0]["workflow_run"]["id"], f"stable-{dev}", work / "artifact") if found else None
        if release_exists(tag):
            bundle, sig = read_back(tag, work / "release")
            if source and feeds.sha256(bundle) != feeds.sha256(source[0]):
                print(f"{tag} exists with a different bundle than the artifact; nothing changed", file=sys.stderr)
                return 5
            write_alpha(version, repo, tag, bundle, sig)
            if source:
                keep_symbols(work / "artifact")
            return 0
        feeds.gh("release", "create", tag, str(source[0]), str(source[1]), "--title", tag, "--notes", f"Promoted from {dev}.", "--prerelease")
        bundle, sig = read_back(tag, work / "release")
        if feeds.sha256(bundle) != feeds.sha256(source[0]):
            feeds.gh("release", "delete", tag, "--yes", "--cleanup-tag")
            print(f"{tag}'s bundle differs from the artifact; the release is deleted and the alpha feed untouched", file=sys.stderr)
            return 4
        write_alpha(version, repo, tag, source[0], source[1])
        keep_symbols(work / "artifact")
    return 0


def promote_latest(soak=False, seconds=None, dry_run=False):
    dev = read_feed_version("dev")
    match = dev and re.fullmatch(r"0\.1\.0-dev\.([1-9][0-9]*)", dev)
    if not match:
        print("no valid Dev version in dev release latest.json", file=sys.stderr)
        return 3
    n = match.group(1)
    version = f"0.1.0-alpha.{n}"
    alpha = read_feed_version("alpha") if release_exists("alpha") else None
    if alpha == version:
        print(f"alpha is already on {version} (from {dev})")
        return 0
    found = artifacts(f"stable-{dev}")
    if not found:
        return missing_artifact(dev)
    if dry_run:
        print(f"dev: {dev}")
        print(f"alpha: {alpha or 'none'}")
        print(f"artifact: stable-{dev} present (run {found[0]['workflow_run']['id']})")
        return 0
    if soak:
        rc = run_soak(seconds)
        if rc != 0:
            print(f"soak failed (exit {rc}); aborting promote of {dev}", file=sys.stderr)
            return rc
    return promote_version(dev, n, found=found)


def parse_latest_args(args):
    soak = dry_run = False
    seconds = None
    i = 0
    while i < len(args):
        arg = args[i]
        if arg == "--latest":
            i += 1
        elif arg == "--soak":
            soak = True
            i += 1
        elif arg == "--dry-run":
            dry_run = True
            i += 1
        elif arg == "--seconds" and i + 1 < len(args):
            try:
                seconds = float(args[i + 1])
                if seconds <= 0:
                    return None
            except ValueError:
                return None
            i += 2
        else:
            return None
    return soak, seconds, dry_run


def main(argv):
    if argv[1:] == ["versions"]:
        backfill()
        return 0
    if "--latest" in argv[1:]:
        parsed = parse_latest_args(argv[1:])
        if parsed is None:
            print("usage: promote.py --latest [--soak] [--seconds N] [--dry-run]", file=sys.stderr)
            return 2
        return promote_latest(*parsed)
    match = len(argv) == 2 and re.fullmatch(r"0\.1\.0-dev\.([1-9][0-9]*)", argv[1])
    if not match:
        print("usage: promote.py 0.1.0-dev.<n> | versions", file=sys.stderr)
        return 2
    return promote_version(argv[1], match.group(1))


if __name__ == "__main__":
    sys.exit(main(sys.argv))
