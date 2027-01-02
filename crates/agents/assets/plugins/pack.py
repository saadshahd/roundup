#!/usr/bin/env python3
"""Rebuild the bundle at a moo.md commit; never used at Agent startup.

pack.py                                   # moo.md main, from a fresh clone
pack.py --source CHECKOUT --commit REV    # a commit of a local checkout
"""
import argparse
import base64
import gzip
import hashlib
import json
import pathlib
import subprocess
import tempfile

REPOSITORY = "https://github.com/saadshahd/moo.md"
PLUGINS = ["hope", "hunch", "hold", "sound", "structure", "craft", "design"]
EXTRA = ["opencode", "package.json", "LICENSE"]


def packed_content(content):
    """Text as itself, so the archive stays small and readable; any other bytes as base64."""
    try:
        return content.decode("utf-8")
    except UnicodeDecodeError:
        return {"base64": base64.b64encode(content).decode()}


def pack(source, rev, out):
    """Write the archive, its digest, its inventory and `pin.rs` from the Git objects of `rev`."""
    def git(*args):
        return subprocess.check_output(["git", "-C", str(source), *args])

    commit = git("rev-parse", f"{rev}^{{commit}}").decode().strip()
    assets = []
    for row in git("ls-tree", "-r", commit, *PLUGINS, *EXTRA).decode().splitlines():
        metadata, path = row.split("\t")
        mode, kind, blob = metadata.split()
        assert kind == "blob" and mode in ("100644", "100755"), row
        content = git("cat-file", "blob", blob)
        assets.append(dict(path=path, mode=int(mode[-3:], 8), sha256=hashlib.sha256(content).hexdigest(),
                           blob=blob, content=packed_content(content)))
    contents = {a["path"]: a["content"] for a in assets}
    versions = [(name, json.loads(contents[f"{name}/.claude-plugin/plugin.json"])["version"]) for name in PLUGINS]
    bundle = dict(repository=REPOSITORY, commit=commit, assets=assets)
    encoded = json.dumps(bundle, ensure_ascii=False, separators=(",", ":")).encode()
    packed = gzip.compress(encoded, compresslevel=9, mtime=0)
    (out / "moo.json.gz").write_bytes(packed)
    (out / "moo.sha256").write_text(hashlib.sha256(packed).hexdigest() + "\n")
    (out / "inventory.tsv").write_text("path\tgit-mode\tgit-blob\tsha256\n" + "".join(
        f'{a["path"]}\t{a["mode"]:03o}\t{a["blob"]}\t{a["sha256"]}\n' for a in assets))
    (out / "pin.rs").write_text(
        f'const PIN: &str = "{commit}";\n'
        f"const EXPECTED_ASSETS: usize = {len(assets)};\n\n"
        f"pub const PLUGINS: [(&str, &str); {len(versions)}] = [\n"
        + "".join(f"    ({json.dumps(name)}, {json.dumps(version)}),\n" for name, version in versions)
        + "];\n")
    print(f"{commit}: {len(assets)} pinned files, {len(packed)} compressed bytes")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--source", type=pathlib.Path, help="a moo.md checkout; default: clone it")
    parser.add_argument("--commit", default="HEAD", help="the commit to pin; default: HEAD of the source")
    parser.add_argument("--out", type=pathlib.Path, default=pathlib.Path(__file__).parent)
    args = parser.parse_args()
    if args.source:
        return pack(args.source, args.commit, args.out)
    with tempfile.TemporaryDirectory() as clone:
        subprocess.check_call(["git", "clone", "--quiet", REPOSITORY, clone])
        pack(clone, args.commit, args.out)


if __name__ == "__main__":
    main()
