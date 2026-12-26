#!/usr/bin/env bash
set -eo pipefail
rust_base="$BASE"
[ -z "$CI3781_CACHE" ] || rust_base=''
outputs=$(python3 loop/affected.py plan "$BASE" "$rust_base")
echo "$outputs" >>"$GITHUB_OUTPUT"
