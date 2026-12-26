#!/usr/bin/env bash
set -eo pipefail
rust_base="$BASE"
[ -z "$CI3781_CACHE" ] || rust_base=''
rust=$(python3 loop/affected.py rust "$rust_base")
[ -z "$rust_base" ] || git diff --quiet "$rust_base" -- tools/contracts/ || rust=all
web=$(python3 loop/affected.py web "$BASE")
captures=''; [ -z "$BASE" ] || git diff --quiet "$BASE" -- apps/desktop/src/testing/captures.ts || captures=all
web=${captures:-$web}
ping=$(python3 loop/affected.py ping "$rust_base")
install=''; [ -z "$BASE" ] || ! git diff --quiet "$BASE" -- 'loop/install*' install.sh .github/workflows/check.yml && install=true || true
chromium=$(python3 loop/affected.py chromium "$BASE" | jq -Rnc '[inputs] | select(. != [])')
mac=$(python3 loop/affected.py mac "$rust_base")
count=${captures:-$(python3 loop/affected.py web-count "$BASE")}
web_shards=$(python3 loop/affected.py shards "${count:-1}")
first=$(python3 loop/affected.py first "$BASE" | tr '\n' ' ')
{
  echo "rust=${rust:+true}"
  echo "mac=$mac"
  echo "ping=${ping:+true}"
  echo "web=${web:+true}"
  echo "web_shards=$web_shards"
  echo "chromium=$chromium"
  echo "first=$first"
  echo "install=$install"
} >>"$GITHUB_OUTPUT"
