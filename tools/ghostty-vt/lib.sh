# shellcheck shell=bash

ghostty_vt_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck disable=SC2034
ghostty_vt_root=$(cd "$ghostty_vt_dir/../.." && pwd)

GHOSTTY_VT_CACHE_DIR=${GHOSTTY_VT_CACHE_DIR:-$HOME/.cache/roundup/ghostty-vt}

gvt_host_target() {
    case "$(uname -s)-$(uname -m)" in
        Darwin-arm64) echo aarch64-apple-darwin ;;
        Darwin-x86_64) echo x86_64-apple-darwin ;;
        Linux-x86_64) echo x86_64-unknown-linux-gnu ;;
        Linux-aarch64) echo aarch64-unknown-linux-gnu ;;
        *) echo "no pinned target for $(uname -s)-$(uname -m)" >&2; return 2 ;;
    esac
}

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

gvt_patches() {
    python3 - "$ghostty_vt_dir/manifest.json" <<'PY'
import json, sys
with open(sys.argv[1]) as f:
    patches = json.load(f)["source"]["patches"]
for name, digest in patches.items():
    print(f"{digest}  {name}")
PY
}

gvt_check_patches() {
    dir=$1
    diff "$dir/PATCHES" <(gvt_patches 2>/dev/null) >/dev/null 2>&1 \
        || { echo "the library staged in $dir was not built with the patches manifest.json lists" >&2; return 1; }
}

gvt_write_shasums() {
    dir=$1
    python3 - "$dir" <<'PY'
import hashlib, os, sys
root = sys.argv[1]
rows = []
for current, _dirs, files in os.walk(root):
    for name in files:
        path = os.path.join(current, name)
        rel = os.path.relpath(path, root)
        if rel == "SHA256SUMS":
            continue
        with open(path, "rb") as f:
            digest = hashlib.sha256(f.read()).hexdigest()
        rows.append(f"{rel}  {digest}")
for row in sorted(rows):
    print(row)
PY
}

gvt_check_shasums() {
    dir=$1
    (cd "$dir" && diff -u <(LC_ALL=C sort "$dir/SHA256SUMS") <(gvt_write_shasums "$dir" | LC_ALL=C sort) >/dev/null) \
        || { echo "SHA256SUMS does not match the staged files in $dir" >&2; return 1; }
}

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

    gvt_check_patches "$dir" || return 1
    gvt_check_shasums "$dir" || return 1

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

gvt_verify_ci_staging() {
    dir=$1
    target=$2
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

    gvt_check_patches "$dir" || return 1
    gvt_check_shasums "$dir" || return 1

    python3 - "$dir" "$ghostty_vt_dir/manifest.json" <<'PY' || return 1
import hashlib, json, os, sys
root, manifest = sys.argv[1], sys.argv[2]
with open(manifest) as f:
    pinned = json.load(f)["targets"]["aarch64-apple-darwin"]["artifacts"]
missing = 0
for rel, want in pinned.items():
    if not rel.startswith("include/"):
        continue
    path = os.path.join(root, rel)
    if not os.path.isfile(path):
        print(f"pinned header missing from staging: {rel}", file=sys.stderr)
        missing += 1
        continue
    got = hashlib.sha256(open(path, "rb").read()).hexdigest()
    if got != want:
        print(f"header checksum mismatch: {rel}\n  manifest: {want}\n  staged:   {got}", file=sys.stderr)
        missing += 1
if missing:
    sys.exit(1)
PY
    echo "verified CI staging in $dir for $target"
}
