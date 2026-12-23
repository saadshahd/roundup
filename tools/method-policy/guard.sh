#!/usr/bin/env bash
set -euo pipefail
cd "${1:-.}"
files=(crates/rupd/src/connection.rs crates/rupd/src/auto.rs crates/rupd/src/selectors.rs
    crates/rupd/src/route/mod.rs crates/rupd/src/route/gates.rs)
found=$(grep -lPz '(\bmethod\s*[!=]=\s*"|matches!\(\s*(&\s*)?method\b|match\s+(&\s*)?method\s*\{)' "${files[@]}" || true)
if [ -n "$found" ]; then
    echo "method name compared outside crates/rupd/src/route/policy.rs:" >&2
    echo "$found" >&2
    exit 1
fi
