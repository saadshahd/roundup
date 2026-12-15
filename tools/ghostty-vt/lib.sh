# shellcheck shell=bash
# Shared helpers for the libghostty-vt packaging scripts. Sourced by build.sh,
# fetch.sh and the CI/dev paths; see README.md.

# repo directory holding manifest.json (tools/ghostty-vt) and the repo root
# beside it. ghostty_vt_root is used by build.sh's default staging dir; it is
# invisible to shellcheck when only this file is checked.
ghostty_vt_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck disable=SC2034
ghostty_vt_root=$(cd "$ghostty_vt_dir/../.." && pwd)

GHOSTTY_VT_CACHE_DIR=${GHOSTTY_VT_CACHE_DIR:-$HOME/.cache/roundup/ghostty-vt}

# The host target triple used as a manifest key. zig's own triple is the zig
# form (aarch64-macos); gvt_zig_target maps between the two.
gvt_host_target() {
    case "$(uname -s)-$(uname -m)" in
        Darwin-arm64) echo aarch64-apple-darwin ;;
        Darwin-x86_64) echo x86_64-apple-darwin ;;
        Linux-x86_64) echo x86_64-unknown-linux-gnu ;;
        Linux-aarch64) echo aarch64-unknown-linux-gnu ;;
        *) echo "no pinned target for $(uname -s)-$(uname -m)" >&2; return 2 ;;
    esac
}

# zig's -Dtarget form for a manifest triple, or the empty string when it is
# the host target (a native build keeps build.zig's own macos handling).
gvt_zig_target() {
    target=$1
    case "$target" in
        aarch64-apple-darwin) echo aarch64-macos ;;
        x86_64-apple-darwin) echo x86_64-macos ;;
        x86_64-unknown-linux-gnu) echo x86_64-linux-gnu ;;
        aarch64-unknown-linux-gnu) echo aarch64-linux-gnu ;;
        *) echo "unknown target: $target" >&2; return 2 ;;
    esac
}

# Manifest field reads go through python3 (std lib only), like the other
# repo tooling.
gvt_manifest() {
    python3 - "$ghostty_vt_dir/manifest.json" "$@" <<'PY'
import json, sys
with open(sys.argv[1]) as f:
    doc = json.load(f)
path = sys.argv[2:]
node = doc
for key in path:
    node = node[key]
if isinstance(node, str):
    print(node)
else:
    print(json.dumps(node))
PY
}

# Print the staging file list as "path  sha256", matching SHA256SUMS format.
# SHA256SUMS itself is excluded.
gvt_write_shasums() {
    dir=$1
    python3 - "$dir" <<'PY'
import hashlib, os, sys
root = sys.argv[1]
for current, _dirs, files in os.walk(root):
    for name in sorted(files):
        path = os.path.join(current, name)
        rel = os.path.relpath(path, root)
        if rel == "SHA256SUMS":
            continue
        digest = hashlib.sha256(open(path, "rb").read()).hexdigest()
        print(f"{rel}  {digest}")
PY
}

# Verify a staged tree: layout, SHA256SUMS integrity, and that every pinned
# artifact of <target> in the manifest matches. Prints what it verified.
gvt_verify_staging() {
    dir=$1
    target=$2
    status=$(gvt_manifest targets "$target" status)
    [ "$status" = "verified-local-build" ] || {
        echo "target $target has no pinned artifacts in manifest.json (status: $status)" >&2
        return 1
    }
    [ -f "$dir/SHA256SUMS" ] || { echo "missing SHA256SUMS in $dir" >&2; return 1; }
    [ -f "$dir/LICENSE" ] || { echo "missing LICENSE in $dir" >&2; return 1; }
    [ -d "$dir/include/ghostty" ] || { echo "missing include/ghostty in $dir" >&2; return 1; }
    local dylib static
    case "$target" in
        *-apple-darwin) dylib="$dir/lib/libghostty-vt.1.dylib"; static="$dir/lib/libghostty-vt.a" ;;
        *-linux-gnu) dylib="$dir/lib/libghostty-vt.so.1"; static="$dir/lib/libghostty-vt.a" ;;
        *) echo "no library layout pinned for $target" >&2; return 1 ;;
    esac
    [ -e "$dylib" ] || { echo "missing $dylib" >&2; return 1; }
    [ -f "$static" ] || { echo "missing $static" >&2; return 1; }

    # SHA256SUMS integrity: every staged file must match its recorded hash.
    (cd "$dir" && gvt_write_shasums "$dir" | diff -u "$dir/SHA256SUMS" - >/dev/null) \
        || { echo "SHA256SUMS does not match the staged files in $dir" >&2; return 1; }

    # Pinned artifacts: manifest checksums must match what is staged. The
    # python exit status is the verdict; the caller's if-condition turns
    # set -e off inside the function, so propagate it explicitly.
    python3 - "$dir" "$target" "$ghostty_vt_dir/manifest.json" <<'PY' || return 1
import hashlib, json, os, sys
root, target, manifest = sys.argv[1], sys.argv[2], sys.argv[3]
with open(manifest) as f:
    pinned = json.load(f)["targets"][target]["artifacts"]
missing = 0
for rel, want in pinned.items():
    path = os.path.join(root, rel)
    if not os.path.isfile(path):
        print(f"pinned artifact missing from staging: {rel}", file=sys.stderr)
        missing += 1
        continue
    got = hashlib.sha256(open(path, "rb").read()).hexdigest()
    if got != want:
        print(f"checksum mismatch: {rel}\n  manifest: {want}\n  staged:   {got}", file=sys.stderr)
        missing += 1
if missing:
    sys.exit(1)
PY
    echo "verified staging in $dir against manifest target $target"
}
