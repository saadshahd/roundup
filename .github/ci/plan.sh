#!/usr/bin/env bash
set -eo pipefail
rust_base="$BASE"
[ -z "$CI3781_CACHE" ] || rust_base=''
rust=$(python3 loop/affected.py rust "$rust_base")
[ -z "$rust_base" ] || git diff --quiet "$rust_base" -- tools/contracts/ || rust=all
web=$(python3 loop/affected.py web "$BASE")
[ -z "$BASE" ] || git diff --quiet "$BASE" -- apps/desktop/src/testing/captures.ts || web=all
ping=$(python3 loop/affected.py ping "$rust_base")
install=''; [ -z "$BASE" ] || ! git diff --quiet "$BASE" -- 'loop/install*' install.sh .github/workflows/check.yml && install=true || true
{
  echo "rust=${rust:+true}"
  echo "ping=${ping:+true}"
  echo "web=${web:+true}"
  echo "first=$(python3 loop/affected.py first "$BASE" | tr '\n' ' ')"
  echo "install=$install"
  echo "count=$([ -n "$web" ] && [ "$web" != all ] && echo true)"
} >>"$GITHUB_OUTPUT"
