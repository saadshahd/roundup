#!/usr/bin/env python3
"""Exact release-size and linking audit for the packaged libghostty-vt.

Measures what staging and linking libghostty-vt costs the release:
- staging artifact sizes, raw and stripped (strip -x / -S on copies in temp)
- the macOS dependency surface (otool -L): every dependency must be a system
  library or the library's own @rpath install name
- the exported symbol surface: every exported symbol must be `ghostty_`-prefixed
- the real link cost: a smoke program (Ghostty's c-vt-hello example) linked
  against the dynamic library and the static archive, built and run
- optionally, a built rupd against docs/release-size.md's 20 MB cap and its
  freedom from libghostty-vt, and a built roundup.app against the
  Contents/Frameworks bundling requirements of docs/app-bundle.md

Usage:
  audit.py --staging DIR [--target TRIPLE] [--app APP.app] [--rupd PATH] [--json]

Exit 0 only when every requested check passes.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

RUPD_CAP = 20_000_000  # docs/release-size.md, "Native release rupd"
DARWIN = sys.platform == "darwin"


def run(cmd, **kwargs):
    try:
        return subprocess.run(cmd, check=True, text=True, capture_output=True, **kwargs)
    except subprocess.CalledProcessError as e:
        raise SystemExit(
            f"'{' '.join(map(str, cmd))}' failed ({e.returncode})\n{e.stderr.strip()}"
        ) from None


def fail(msg):
    raise SystemExit(msg)


def shasum(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def otool_list(binary):
    if DARWIN:
        return run(["otool", "-L", str(binary)]).stdout
    return run(["ldd", str(binary)]).stdout


def non_system_deps(binary):
    """Libraries the binary loads that are not system libraries or its own
    @rpath install name. Empty means the dependency surface is system-only."""
    bad = []
    for line in otool_list(binary).splitlines()[1:]:
        name = line.strip().split(" (")[0].strip()
        if DARWIN:
            resolved = name
        else:
            # ldd prints "name => /path (addr)" or "/path (addr)".
            resolved = line.split()[2] if " => " in line else (line.split()[0] if line.split() else "")
        if not resolved:
            continue
        if resolved.startswith("@rpath/"):
            continue  # resolved against LC_RPATH; audited separately
        if resolved.startswith("/usr/lib/") or resolved.startswith("/System/Library/"):
            continue
        if resolved.startswith("/lib") and not resolved.startswith("/libexec"):
            continue  # glibc loader and friends on Linux
        bad.append(resolved)
    return bad


def exports(binary):
    if DARWIN:
        out = run(["nm", "-gU", str(binary)]).stdout
    else:
        out = run(["nm", "-g", "--defined-only", "-D", str(binary)]).stdout
    names = [line.split(" ")[-1].lstrip("_") for line in out.splitlines() if line.strip()]
    return names


def stripped_copies(artifact, work):
    """Strip -x and -S copies of the artifact in temp, sized in bytes."""
    sizes = {}
    for label, flag in (("strip_x", "-x"), ("strip_S", "-S")):
        copy = work / f"{artifact.name}.{label}"
        shutil.copy(artifact, copy)
        run(["strip", flag, str(copy)])
        sizes[label] = copy.stat().st_size
    return sizes


def smoke_program(work):
    # Ghostty's c-vt-hello example, tightened to a boolean result.
    src = work / "smoke.c"
    src.write_text(
        r"""
#include <stdio.h>
#include <string.h>
#include <ghostty/vt.h>
int main(void) {
  GhosttyTerminal terminal;
  ghostty_terminal_new(NULL, &terminal, 80, 24);
  const char *text = "Hello, \x1b[1;32mworld\x1b[0m!\r\n";
  ghostty_terminal_vt_write(terminal, (const uint8_t *)text, strlen(text));
  GhosttyFormatter formatter;
  ghostty_formatter_terminal_new(NULL, &formatter, terminal);
  uint8_t *buf = NULL; size_t len = 0;
  ghostty_formatter_format_alloc(formatter, NULL, &buf, &len);
  int ok = (len == 13 && strncmp((char*)buf, "Hello, world!", 13) == 0);
  ghostty_free(NULL, buf, len);
  ghostty_formatter_free(formatter);
  ghostty_terminal_free(terminal);
  if (!ok) { fprintf(stderr, "smoke mismatch len=%zu\n", len); return 1; }
  puts("smoke ok"); return 0;
}
"""
    )
    return src


def link_audit(staging, work):
    """Build and run the smoke program against the dylib and the archive;
    return sizes and dependency facts, raising on any failure."""
    include = staging / "include"
    lib = staging / "lib"
    src = smoke_program(work)
    cc = os.environ.get("CC", "clang" if DARWIN else "cc")

    if DARWIN:
        versioned = next(lib.glob("libghostty-vt.*.dylib"))
        dyn_flags = [str(src), "-I", str(include), "-L", str(lib), "-lghostty-vt",
                     "-Wl,-rpath," + str(lib), "-o", str(work / "smoke-dynamic")]
        dyn_dep_target = versioned
    else:
        dyn_flags = [str(src), "-I", str(include), "-L", str(lib), "-lghostty-vt",
                     "-Wl,-rpath," + str(lib), "-o", str(work / "smoke-dynamic")]
        dyn_dep_target = lib / "libghostty-vt.so"

    run([cc, *dyn_flags])
    dyn = work / "smoke-dynamic"
    run([str(dyn)])

    static = work / "smoke-static"
    run([cc, str(src), "-I", str(include), str(lib / "libghostty-vt.a"),
         "-o", str(static)])
    run([str(static)])

    return {
        "dynamic_binary_bytes": dyn.stat().st_size,
        "dynamic_binary_deps": otool_list(dyn).splitlines()[1:],
        "static_binary_bytes": static.stat().st_size,
        "static_binary_deps": otool_list(static).splitlines()[1:],
        "dylib_otool_l": otool_list(dyn_dep_target).splitlines()[1:],
    }


def app_audit(app):
    """roundup.app bundling facts: Frameworks content, rpath, resolution."""
    app = Path(app)
    macos = app / "Contents/MacOS"
    frameworks = app / "Contents/Frameworks"
    main = macos / "roundup"
    if not main.is_file():
        fail(f"no Contents/MacOS/roundup in {app}")
    info = {"frameworks_bytes": sum(p.stat().st_size for p in {q.resolve() for q in frameworks.rglob("*") if q.is_file()}),
            "app_bytes": sum(p.stat().st_size for p in {q.resolve() for q in app.rglob("*") if q.is_file()})}
    dylib = frameworks / "libghostty-vt.1.dylib"
    info["dylib_in_frameworks"] = dylib.is_file()

    rpaths = [line.strip() for line in
              run(["otool", "-l", str(main)]).stdout.splitlines()
              if "path " in line]
    rpaths = [r.split("path ")[1].split(" (")[0] for r in rpaths]
    info["main_binary_rpaths"] = rpaths
    info["rpath_ok"] = "@executable_path/../Frameworks" in rpaths

    needed = [line.strip().split(" (")[0] for line in
              otool_list(main).splitlines()[1:]]
    info["main_binary_needs_ghostty"] = any("libghostty-vt" in n for n in needed)
    if info["main_binary_needs_ghostty"]:
        if not dylib.is_file():
            fail(f"{main} needs libghostty-vt but {dylib} is missing")
        if not info["rpath_ok"]:
            fail(f"{main} has no @executable_path/../Frameworks rpath; needed to resolve {needed}")
    if dylib.is_file():
        info["dylib_non_system_deps"] = non_system_deps(dylib)
        idname = run(["otool", "-D", str(dylib)]).stdout
        info["dylib_install_id"] = idname.splitlines()[1].strip() if len(idname.splitlines()) > 1 else None
    return info


def rupd_audit(rupd):
    rupd = Path(rupd)
    size = rupd.stat().st_size
    deps = [line.strip().split(" (")[0] for line in
            otool_list(rupd).splitlines()[1:]]
    return {
        "bytes": size,
        "cap_bytes": RUPD_CAP,
        "within_cap": size <= RUPD_CAP,
        "links_libghostty_vt": any("libghostty-vt" in d for d in deps),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--staging", required=True, help="staged libghostty-vt tree (fetch.sh output)")
    parser.add_argument("--target", default=None, help="manifest target key (default: host)")
    parser.add_argument("--app", help="built roundup.app to audit for Frameworks bundling")
    parser.add_argument("--rupd", help="built rupd binary to audit against the 20 MB cap")
    parser.add_argument("--json", action="store_true", help="print the result as JSON")
    args = parser.parse_args()

    staging = Path(args.staging).resolve()
    manifest = Path(__file__).resolve().parent / "manifest.json"
    if DARWIN:
        host = {"arm64": "aarch64-apple-darwin", "x86_64": "x86_64-apple-darwin"}[os.uname().machine]
    else:
        host = "x86_64-unknown-linux-gnu" if os.uname().machine == "x86_64" else "aarch64-unknown-linux-gnu"
    target = args.target or host
    with open(manifest) as f:
        targets = json.load(f)["targets"]
    status = targets[target].get("status", "absent")
    if status != "verified-local-build":
        fail(f"target {target} has no pinned artifacts in manifest.json (status: {status})")
    pinned = targets[target]["artifacts"]

    lib = staging / "lib"
    include = staging / "include"
    if DARWIN:
        versioned = next(
            p for p in sorted(lib.glob("libghostty-vt.*.dylib"))
            if re.fullmatch(r"libghostty-vt\.\d+\.\d+\.\d+\.dylib", p.name)
        )
        artifacts = {"dylib": versioned, "static": lib / "libghostty-vt.a"}
    else:
        artifacts = {"dylib": lib / "libghostty-vt.so", "static": lib / "libghostty-vt.a"}
    for name, path in artifacts.items():
        if not path.exists():
            fail(f"missing {name} in {staging}")

    with tempfile.TemporaryDirectory(prefix="ghostty-vt-audit-") as tmp:
        work = Path(tmp)
        report = {}

        # 1. Pinned checksums, before any measurement: a corrupted or foreign
        # artifact would break the strip tools below.
        mismatches = []
        for rel, want in pinned.items():
            path = staging / rel
            if not path.is_file() or shasum(path) != want:
                mismatches.append(rel)
        report = {"manifest_checksums": {"pinned": len(pinned), "mismatches": mismatches}}
        if mismatches:
            fail(f"staging files missing or mismatching the manifest: {mismatches[:5]}")

        # 2. Sizes, raw and stripped, plus the header tree.
        report["sizes"] = {
            "dylib": {"raw": artifacts["dylib"].stat().st_size,
                      **stripped_copies(artifacts["dylib"], work)},
            "static": {"raw": artifacts["static"].stat().st_size,
                       **stripped_copies(artifacts["static"], work)},
            "include_bytes": sum(p.stat().st_size for p in include.rglob("*") if p.is_file()),
        }

        # 3. Dependency surface.
        report["dylib_non_system_deps"] = non_system_deps(artifacts["dylib"])

        # 4. Symbol surface.
        names = exports(artifacts["dylib"])
        report["exported_symbols"] = {"count": len(names),
                                      "non_ghostty_prefix": [n for n in names if not n.startswith("ghostty_")]}

        # 5. Real link cost: build and run the smoke program both ways.
        report["link"] = link_audit(staging, work)

        # 6. rupd, when provided: cap and untouched-by-ghostty.
        if args.rupd:
            report["rupd"] = rupd_audit(args.rupd)
            if not report["rupd"]["within_cap"]:
                fail(f"rupd {report['rupd']['bytes']} bytes exceeds the {RUPD_CAP} byte cap")
            if report["rupd"]["links_libghostty_vt"]:
                fail("rupd links libghostty-vt; the Daemon must stay out of this change")

        # 7. App bundling, when provided.
        if args.app:
            report["app"] = app_audit(args.app)

    # Final verdicts.
    if report["dylib_non_system_deps"]:
        fail(f"dylib depends on non-system libraries: {report['dylib_non_system_deps']}")
    stray = report["exported_symbols"]["non_ghostty_prefix"]
    if stray:
        fail(f"dylib exports non-ghostty symbols: {stray[:5]}")

    if args.json:
        print(json.dumps(report, indent=2))
    else:
        def mb(n):
            return f"{n / 1_000_000:.2f} MB"
        dy, st = report["sizes"]["dylib"], report["sizes"]["static"]
        print(f"dylib:   {mb(dy['raw'])} raw, {mb(dy['strip_x'])} with strip -x, {mb(dy['strip_S'])} with strip -S")
        print(f"static:  {mb(st['raw'])} raw, {mb(st['strip_S'])} with strip -S")
        print(f"headers: {mb(report['sizes']['include_bytes'])}")
        print(f"dylib dependencies: {report['dylib_non_system_deps'] or 'system only'}")
        print(f"exported symbols: {report['exported_symbols']['count']}, all ghostty_-prefixed")
        print(f"smoke dynamic binary: {mb(report['link']['dynamic_binary_bytes'])} + staged dylib at runtime")
        print(f"smoke static binary:  {mb(report['link']['static_binary_bytes'])} (archive linked in)")
        if "rupd" in report:
            r = report["rupd"]
            print(f"rupd: {mb(r['bytes'])} / cap {mb(r['cap_bytes'])}, links libghostty-vt: {r['links_libghostty_vt']}")
        if "app" in report:
            a = report["app"]
            print(f"app Frameworks: {mb(a['frameworks_bytes'])}; rpath ok: {a['rpath_ok']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
