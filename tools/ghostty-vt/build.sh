#!/usr/bin/env bash
# Builds libghostty-vt from the pinned Ghostty commit and stages a clean
# install tree (include/, lib/, LICENSE, SHA256SUMS).
# Usage: build.sh [staging-dir]
#
# The staging dir defaults to target/ghostty-vt/staging-<target> in the
# repository. Environment:
#   GHOSTTY_VT_TARGET   target triple from manifest.json (default: host)
#   GHOSTTY_VT_SOURCE   path to an existing Ghostty checkout at the pinned
#                       commit; without it, the commit is fetched into the
#                       cache dir
#   GHOSTTY_VT_ZIG      path to a zig 0.17.x binary; without it, the pinned
#                       zig tarball is downloaded and checksum-verified
#   GHOSTTY_VT_CACHE_DIR  cache dir (default ~/.cache/roundup/ghostty-vt)
#
# On success prints GHOSTTY_VT_LIB_DIR and GHOSTTY_VT_INCLUDE_DIR.
# build.zig's own package fetch (deps.files.ghostty.org, hash-pinned in
# build.zig.zon at the pinned commit) is the only other network access.
set -euo pipefail

# shellcheck source=lib.sh
. "$(cd "$(dirname "$0")" && pwd)"/lib.sh

target=${GHOSTTY_VT_TARGET:-$(gvt_host_target)}
zig_target=$(gvt_zig_target "$target")
staging=${1:-$ghostty_vt_root/target/ghostty-vt/staging-$target}
cache=$GHOSTTY_VT_CACHE_DIR

commit=$(gvt_manifest source commit)
zig_version=$(gvt_manifest toolchain zig)
short=$(gvt_manifest source commit_short)

# Zig 0.17.x: the pinned patch version or a newer one (libghostty-vt accepts
# any 0.17.x, see PACKAGING-LIBGHOSTTY.md).
resolve_zig() {
    if [ -n "${GHOSTTY_VT_ZIG:-}" ]; then
        echo "$GHOSTTY_VT_ZIG"
        return
    fi
    if command -v zig >/dev/null 2>&1; then
        found=$(zig version)
        case "$found" in
            0.17.*) command -v zig; return ;;
        esac
    fi
    mkdir -p "$cache/zig"
    lock=$cache/zig/$zig_version.version
    if [ ! -f "$lock" ]; then
        want=$(gvt_manifest toolchain downloads "$target" sha256)
        url=$(gvt_manifest toolchain downloads "$target" url)
        tarball=$cache/zig/$(basename "$url")
        echo "downloading pinned zig $zig_version for $target" >&2
        curl -fsSL "$url" -o "$tarball"
        got=$(shasum -a 256 "$tarball" | cut -d' ' -f1)
        [ "$got" = "$want" ] || { echo "zig checksum mismatch: $got" >&2; exit 1; }
        tar -xJf "$tarball" -C "$cache/zig"
        echo "$got" > "$lock"
    fi
    echo "$cache/zig/zig-$zig_version/bin/zig"
}

resolve_source() {
    if [ -n "${GHOSTTY_VT_SOURCE:-}" ]; then
        at=$(git -C "$GHOSTTY_VT_SOURCE" rev-parse HEAD)
        [ "$at" = "$commit" ] || {
            echo "GHOSTTY_VT_SOURCE is at $at, manifest pins $commit" >&2
            exit 1
        }
        echo "$GHOSTTY_VT_SOURCE"
        return
    fi
    src=$cache/ghostty-$short
    if [ ! -d "$src/.git" ]; then
        echo "fetching pinned ghostty commit $short into $src" >&2
        rm -rf "$src"
        git init -q "$src"
        git -C "$src" remote add origin "$(gvt_manifest source repository)"
        git -C "$src" fetch -q --depth 1 origin "$commit"
        git -C "$src" checkout -q --detach FETCH_HEAD
    else
        at=$(git -C "$src" rev-parse HEAD)
        [ "$at" = "$commit" ] || {
            echo "cached source $src is at $at, manifest pins $commit" >&2
            exit 1
        }
    fi
    echo "$src"
}

src=$(resolve_source)
zig=$(resolve_zig)
[ "$("$zig" version)" = "$zig_version" ] || { echo "zig $("$zig" version) is not $zig_version" >&2; exit 1; }
echo "building libghostty-vt $short from $src with $zig" >&2

prefix=$(mktemp -d)
global_cache=$cache/build-cache-$target
mkdir -p "$global_cache" "$prefix"

# $ghostty_vt_dir is assigned in lib.sh; shellcheck cannot follow the source.
# shellcheck disable=SC2154
flags=$(python3 -c 'import json,sys; print(" ".join(json.load(open(sys.argv[1]))["build_flags"]))' "$ghostty_vt_dir/manifest.json")
# A native build keeps build.zig's own target handling; a cross build pins it.
target_flags=""
host=$(gvt_host_target)
[ "$target" = "$host" ] || target_flags="-Dtarget=$zig_target"

# Intentional word splitting: build_flags is a list of zig -D options.
# shellcheck disable=SC2086
(cd "$src" && ZIG_GLOBAL_CACHE_DIR="$global_cache" "$zig" build --prefix "$prefix" $flags $target_flags) 1>&2

# Build sanity checks before staging.
pkgcfg=$prefix/lib/pkgconfig/libghostty-vt.pc
[ -f "$pkgcfg" ] || { echo "build installed no pkg-config file" >&2; exit 1; }
grep -q "Version: .*$short" "$pkgcfg" || {
    echo "built library reports $(sed -n 's/^Version: //p' "$pkgcfg"), expected the pinned commit $short" >&2
    exit 1
}
if [ "$(uname -s)" = Darwin ]; then
    for f in "$prefix"/lib/libghostty-vt.*.*.*.dylib; do
        case "${f##*/}" in
            libghostty-vt.*.*.*.dylib) versioned=$f ;;
        esac
    done
    deps=$(otool -L "$versioned" | tail -n +2 | awk '{print $1}' | grep -v '^@rpath/' | grep -v '^/usr/lib/' || true)
    [ -z "$deps" ] || { echo "dylib depends on non-system libraries:" >&2; echo "$deps" >&2; exit 1; }
    exports=$(nm -gU "$versioned" | awk '{print $3}' | sed 's/^_//' | grep -vc '^ghostty_' || true)
else
    deps=$(ldd "$prefix"/lib/libghostty-vt.so* 2>/dev/null | awk '{print $3}' | grep -v '^/lib' | grep -v '^/usr/lib' || true)
    [ -z "$deps" ] || { echo "library depends on non-system libraries:" >&2; echo "$deps" >&2; exit 1; }
    exports=$(nm -g --defined-only -D "$prefix"/lib/libghostty-vt.so* | awk '{print $3}' | sed 's/^_//' | grep -vc '^ghostty_' || true)
fi
[ "$exports" -eq 0 ] || { echo "library exports $exports non-ghostty symbols" >&2; exit 1; }

# Clean staging tree. Symlinks (libghostty-vt.dylib -> .1.dylib -> .1.1.1.dylib)
# carry the SONAME lookup; cp -R keeps them. The build's pkgconfig and CMake
# files name the build prefix (a temp dir), so they are not shipped.
rm -rf "$staging"
mkdir -p "$staging/lib"
cp -R "$prefix/include" "$staging/include"
cp -R "$prefix/lib/." "$staging/lib/"
rm -rf "$staging/lib/pkgconfig" "$staging/lib/cmake"
cp "$src/LICENSE" "$staging/LICENSE"
(cd "$staging" && gvt_write_shasums "$staging" > SHA256SUMS)

# The pinned artifacts come from the verified local build. A rebuild that
# matches them byte for byte is recorded; a mismatch only warns here —
# fetch.sh is what refuses to hand out a tree that misses the manifest.
if [ "$target" = "$host" ]; then
    if gvt_verify_staging "$staging" "$target" >/dev/null 2>&1; then
        echo "reproduced the pinned artifacts for $target byte for byte" >&2
    else
        echo "WARNING: this rebuild differs from the pinned artifacts in manifest.json" >&2
        echo "WARNING: fetch.sh/audit.py verify against the pinned checksums; refresh them only from an approved build" >&2
    fi
fi

rm -rf "$prefix"
echo "staged libghostty-vt $short in $staging"
echo "GHOSTTY_VT_LIB_DIR=$staging/lib"
echo "GHOSTTY_VT_INCLUDE_DIR=$staging/include"
