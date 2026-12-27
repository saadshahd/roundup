#!/usr/bin/env bash
# The tests of CI's own tools: each runs when the diff against $BASE changes its tool, or when there is no base. One
# failure stops none of the others.
set -uo pipefail
failed=0
changed() { [ -z "${BASE:-}" ] || ! git diff --quiet "$BASE" -- "$1"; }
prove() { echo "$*"; "$@" || failed=1; }
if changed .github/actions/setup/; then # CI4018
  prove node --test .github/actions/setup/cache.test.mjs
  prove node --test .github/actions/setup/lane-budget.test.mjs
fi
if changed .github/ci/; then
  prove python3 -B .github/ci/rust_state.test.py
  prove python3 -B .github/ci/node_modules.test.py
fi
if changed tools/e14/; then
  prove python3 -m pip install -r tools/e14/requirements.txt
  prove python3 tools/e14/observe.test.py
fi
exit "$failed"
