#!/usr/bin/env bash
set -euo pipefail

# shellcheck source=lib.sh
. "$(cd "$(dirname "$0")" && pwd)"/lib.sh

target=${GHOSTTY_VT_TARGET:-$(gvt_host_target)}
staging=${1:-$GHOSTTY_VT_CACHE_DIR/staging-$(uname -s)-$(uname -m)}

if ! gvt_verify_ci_staging "$staging" "$target" >/dev/null 2>&1; then
    # shellcheck disable=SC2154
    "$ghostty_vt_dir/build.sh" "$staging" 1>&2
fi

gvt_verify_ci_staging "$staging" "$target" 1>&2

if [ "$(uname -s)" = Linux ] && [ "${GHOSTTY_VT_VULKAN:-true}" = true ]; then
    dpkg -s mesa-vulkan-drivers libvulkan1 >/dev/null 2>&1 || {
        sudo apt-get update -qq
        sudo apt-get install -y -qq -o DPkg::Lock::Timeout=300 mesa-vulkan-drivers libvulkan1
    }
fi

if [ -n "${GITHUB_ENV:-}" ]; then
    {
        echo "GHOSTTY_VT_LIB_DIR=$staging/lib"
        echo "LD_LIBRARY_PATH=$staging/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
        echo "GHOSTTY_VT_INCLUDE_DIR=$staging/include"
    } >>"$GITHUB_ENV"
fi

echo "GHOSTTY_VT_LIB_DIR=$staging/lib"
echo "GHOSTTY_VT_INCLUDE_DIR=$staging/include"
