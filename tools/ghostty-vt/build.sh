#!/usr/bin/env bash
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
    zig_dir=$cache/zig/$zig_version
    if [ ! -f "$lock" ] || [ ! -x "$zig_dir/zig" ]; then
        want=$(gvt_manifest toolchain downloads "$target" sha256)
        url=$(gvt_manifest toolchain downloads "$target" url)
        tarball=$cache/zig/$(basename "$url")
        echo "downloading pinned zig $zig_version for $target" >&2
        curl -fsSL "$url" -o "$tarball"
        got=$(shasum -a 256 "$tarball" | cut -d' ' -f1)
        [ "$got" = "$want" ] || { echo "zig checksum mismatch: $got" >&2; exit 1; }
        rm -rf "$zig_dir"
        mkdir -p "$zig_dir"
        tar -xJf "$tarball" -C "$zig_dir" --strip-components=1
        echo "$got" > "$lock"
    fi
    echo "$zig_dir/zig"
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

apply_patches() {
    from=$1
    patched=$cache/ghostty-$short-patched
    rm -rf "$patched"
    git clone -q --no-checkout "$from" "$patched"
    git -C "$patched" checkout -q --detach "$commit" || exit 1
    # shellcheck disable=SC2154
    (cd "$ghostty_vt_dir/patches" && gvt_patches | shasum -a 256 -c - 1>&2) || {
        echo "patches/ does not match manifest.json" >&2
        exit 1
    }
    gvt_patches | while read -r _ patch; do
        git -C "$patched" apply "$ghostty_vt_dir/patches/$patch" || {
            echo "$patch does not apply to ghostty $short" >&2
            exit 1
        }
    done || exit 1
    echo "$patched"
}

src=$(resolve_source)
src=$(apply_patches "$src")
zig=$(resolve_zig)
[ "$("$zig" version)" = "$zig_version" ] || { echo "zig $("$zig" version) is not $zig_version" >&2; exit 1; }
echo "building libghostty-vt $short from $src with $zig" >&2

prefix=$(mktemp -d)
global_cache=$cache/build-cache-$target
mkdir -p "$global_cache" "$prefix"

# shellcheck disable=SC2154
flags=$(python3 -c 'import json,sys; print(" ".join(json.load(open(sys.argv[1]))["build_flags"]))' "$ghostty_vt_dir/manifest.json")
target_flags="-Dcpu=baseline"
host=$(gvt_host_target)
[ "$target" = "$host" ] || target_flags="-Dtarget=$zig_target -Dcpu=baseline"

# shellcheck disable=SC2086
(cd "$src" && ZIG_GLOBAL_CACHE_DIR="$global_cache" "$zig" build --prefix "$prefix" $flags $target_flags) 1>&2

pkgcfg=$prefix/lib/pkgconfig/libghostty-vt.pc
[ -f "$pkgcfg" ] || { echo "build installed no pkg-config file" >&2; exit 1; }
grep -q "Version: .*$short" "$pkgcfg" || {
    echo "built library reports $(sed -n 's/^Version: //p' "$pkgcfg"), expected the pinned commit $short" >&2
    exit 1
}
case "$target" in
    *apple-darwin)
        for f in "$prefix"/lib/libghostty-vt.*.*.*.dylib; do
            case "${f##*/}" in
                libghostty-vt.*.*.*.dylib) versioned=$f ;;
            esac
        done
        deps=$(otool -L "$versioned" | tail -n +2 | awk '{print $1}' | grep -v '^@rpath/' | grep -v '^/usr/lib/' || true)
        [ -z "$deps" ] || { echo "dylib depends on non-system libraries:" >&2; echo "$deps" >&2; exit 1; }
        names=$(nm -gU "$versioned" | awk '{print $3}' | sed 's/^_//')
        ;;
    *)
        deps=$(ldd "$prefix"/lib/libghostty-vt.so* 2>/dev/null | awk '{print $3}' | grep -v '^/lib' | grep -v '^/usr/lib' || true)
        [ -z "$deps" ] || { echo "library depends on non-system libraries:" >&2; echo "$deps" >&2; exit 1; }
        names=$(nm -g --defined-only -D "$prefix"/lib/libghostty-vt.so* | awk '{print $3}' | sed 's/^_//')
        ;;
esac
exports=$(printf '%s\n' "$names" | grep -v '^ghostty_' | grep -v '^$' | sort -u || true)
[ -z "$exports" ] || { echo "library exports non-ghostty symbols:" >&2; echo "$exports" >&2; exit 1; }

rm -rf "$staging"
mkdir -p "$staging/lib"
cp -R "$prefix/include" "$staging/include"
cp -R "$prefix/lib/." "$staging/lib/"
rm -rf "$staging/lib/pkgconfig" "$staging/lib/cmake"
gvt_patches > "$staging/PATCHES"
cp "$src/LICENSE" "$staging/LICENSE"
(cd "$staging" && gvt_write_shasums "$staging" > SHA256SUMS)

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
