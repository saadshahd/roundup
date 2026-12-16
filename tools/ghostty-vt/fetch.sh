#!/usr/bin/env bash
set -euo pipefail

# shellcheck source=lib.sh
. "$(cd "$(dirname "$0")" && pwd)"/lib.sh

target=${GHOSTTY_VT_TARGET:-$(gvt_host_target)}
staging=${1:-$GHOSTTY_VT_CACHE_DIR/staging-$target}

stage_from_prebuilt() {
    local license=$GHOSTTY_VT_PREBUILT_DIR/LICENSE
    [ -f "$license" ] || license=$GHOSTTY_VT_PREBUILT_DIR/../LICENSE
    [ -f "$license" ] || { echo "no LICENSE next to $GHOSTTY_VT_PREBUILT_DIR" >&2; exit 1; }
    rm -rf "$staging"
    mkdir -p "$staging/lib"
    cp -R "$GHOSTTY_VT_PREBUILT_DIR/include" "$staging/include"
    cp -R "$GHOSTTY_VT_PREBUILT_DIR/lib/." "$staging/lib/"
    cp "$license" "$staging/LICENSE"
    (cd "$staging" && gvt_write_shasums "$staging" > SHA256SUMS)
}

if [ "${GHOSTTY_VT_BUILD_FROM_SOURCE:-0}" = 1 ]; then
    # shellcheck disable=SC2154
    "$ghostty_vt_dir/build.sh" "$staging" 1>&2
else
    if ! [ -d "$staging" ] || ! gvt_verify_staging "$staging" "$target" >/dev/null 2>&1; then
        if [ -n "${GHOSTTY_VT_PREBUILT_DIR:-}" ]; then
            echo "(re)staging from $GHOSTTY_VT_PREBUILT_DIR" >&2
            stage_from_prebuilt
        else
            echo "no verified staging tree cached; building from source" >&2
            # shellcheck disable=SC2154
            "$ghostty_vt_dir/build.sh" "$staging" 1>&2
        fi
    fi
fi

gvt_verify_staging "$staging" "$target"
echo "staged libghostty-vt for $target in $staging"
echo "GHOSTTY_VT_LIB_DIR=$staging/lib"
echo "GHOSTTY_VT_INCLUDE_DIR=$staging/include"
