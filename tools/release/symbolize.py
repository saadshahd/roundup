#!/usr/bin/env python3
"""HD8493e: turn a Daemon's hot sample (`hot-sample-<n>.txt`) into function names with `atos`, using the symbol file `promote.py` kept for its build UUID."""
import os
import pathlib
import subprocess
import sys
import tarfile
import tempfile


def symbols_dir():
    return pathlib.Path(
        os.environ.get("ROUNDUP_SYMBOLS")
        or pathlib.Path.home() / ".roundup" / "symbols"
    )


def demangle(text):
    """`atos` leaves Rust v0 names mangled; `rustfilt` rewrites each one in place. Without it, or when it fails, the lines stay as `atos` gave them."""
    try:
        done = subprocess.run(
            [os.environ.get("RUSTFILT", "rustfilt")],
            input=text,
            capture_output=True,
            text=True,
        )
    except OSError:
        return text
    return done.stdout if done.returncode == 0 else text


def pack(release, out):
    """The shipped rupd's symbols, named by its build UUID, travel beside the bundle and never inside it."""
    shown = subprocess.run(
        [
            os.environ.get("DWARFDUMP", "dwarfdump"),
            "--uuid",
            str(pathlib.Path(release) / "rupd"),
        ],
        capture_output=True,
        text=True,
    )
    words = shown.stdout.split()
    dsym = pathlib.Path(release) / "rupd.dSYM"
    if shown.returncode != 0 or len(words) < 2 or not dsym.is_dir():
        print(f"no rupd build UUID or rupd.dSYM in {release}", file=sys.stderr)
        return 1
    dsym = (
        dsym.resolve()
    )
    if not any(
        p.is_file() for p in (dsym / "Contents" / "Resources" / "DWARF").glob("*")
    ):
        print(f"{dsym} holds no Contents/Resources/DWARF file", file=sys.stderr)
        return 1
    with tarfile.open(
        pathlib.Path(out) / f"rupd-{words[1]}.dSYM.tar.gz", "w:gz"
    ) as tar:
        tar.add(dsym, arcname="rupd.dSYM")
    return 0


def main(argv):
    if len(argv) == 4 and argv[1] == "pack":
        return pack(argv[2], argv[3])
    if len(argv) != 2:
        print(
            "usage: symbolize.py <hot-sample-file> | pack <release dir> <out dir>",
            file=sys.stderr,
        )
        return 2
    lines = pathlib.Path(argv[1]).read_text().splitlines()
    if (
        len(lines) < 2
        or not lines[0].startswith("uuid ")
        or not lines[1].startswith("load ")
    ):
        print(
            f"{argv[1]} is not a hot sample: its first lines are `uuid <build UUID>` and `load <address>`",
            file=sys.stderr,
        )
        return 2
    uuid, load = lines[0].split(maxsplit=1)[1], lines[1].split(maxsplit=1)[1]
    archive = symbols_dir() / f"{uuid}.dSYM.tar.gz"
    if not archive.is_file():
        print(
            f"no symbol file for build UUID {uuid}: looked for {archive}",
            file=sys.stderr,
        )
        return 1
    atos = os.environ.get("ATOS", "atos")
    with tempfile.TemporaryDirectory() as work:
        with tarfile.open(archive) as tar:
            tar.extractall(work, filter="data")
        dwarf = next(pathlib.Path(work).glob("*.dSYM/Contents/Resources/DWARF/*"), None)
        if dwarf is None:
            print(f"{archive} holds no DWARF file", file=sys.stderr)
            return 1
        for line in lines[2:]:
            words = line.split()
            if len(words) < 3 or words[0] != "thread":
                continue
            print(" ".join(words[:3]))
            addresses = words[3:]
            if not addresses:
                continue
            done = subprocess.run(
                [atos, "-o", str(dwarf), "-l", load, "-arch", "arm64", *addresses],
                capture_output=True,
                text=True,
            )
            if done.returncode != 0:
                print(f"{atos} failed: {done.stderr.strip()}", file=sys.stderr)
                return 1
            for name in demangle(done.stdout).splitlines():
                print(f"  {name}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
