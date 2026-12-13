"""R4132b: compare local commit blob lengths without reading measurement dumps."""
import os
import subprocess
import sys

LIMIT = 1_000_000
ICONS = {
    b"apps/desktop/src-tauri/icons/artwork.png",
    b"apps/desktop/src-tauri/icons/icon.png",
    b"apps/desktop/src-tauri/icons/social-preview.png",
}


def git(*args):
    # Partial clones must fail on missing objects rather than fetching evidence.
    return subprocess.check_output(
        ["git", *args], stderr=subprocess.PIPE,
        env={**os.environ, "GIT_NO_LAZY_FETCH": "1", "GIT_OPTIONAL_LOCKS": "0"},
    )


def sizes(commit):
    result = {}
    for entry in git("ls-tree", "--full-tree", "-rlz", commit).split(b"\0"):
        if not entry:
            continue
        header, path = entry.split(b"\t", 1)
        _, kind, oid, size = header.split()
        if kind == b"blob":
            result[path] = (int(size), oid)
    return result


def main():
    if len(sys.argv) > 2:
        print("file-size: expected at most one local base commit", file=sys.stderr)
        return 2
    base = (sys.argv[1] if len(sys.argv) == 2 else "") or os.environ.get("BASE", "")
    try:
        if base:
            base = git("rev-parse", "--verify", "--end-of-options", f"{base}^{{commit}}").decode().strip()
        else:
            base = git("merge-base", "HEAD", "origin/main").decode().strip()
        before = sizes(base)
        after = sizes("HEAD")
    except (OSError, subprocess.CalledProcessError, ValueError) as error:
        detail = error.stderr.decode(errors="replace") if isinstance(error, subprocess.CalledProcessError) else str(error)
        print(f"file-size: cannot read local Git input ({base or 'HEAD / origin/main'}): {detail}", file=sys.stderr)
        return 2

    # A blob whose base path is gone moved; it grew nothing. Each move exempts one path.
    moved = [oid for path, (_, oid) in before.items() if path not in after]
    failed = False
    for path, (size, oid) in after.items():
        was = before.get(path, (0, None))[0]
        if path in ICONS or size <= LIMIT or size <= was:
            continue
        if oid in moved:
            moved.remove(oid)
            continue
        print(f"file-size: {os.fsdecode(path)}: {size} bytes (base {was}; limit {LIMIT})")
        failed = True
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
