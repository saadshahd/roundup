#!/usr/bin/env bash
set -euo pipefail
cd "${1:-.}"
found=$(find crates/rupd/src -name '*.rs' ! -name '*tests.rs' ! -path '*/tests/*' | sort | while read -r file; do
    perl -0777 -ne 's/#\[cfg\(test\)\].*//s; print "$ARGV\n" if /\.call\(\s*[^"]*?,\s*"(todo|pad|rail)\./' "$file"
done)
if [ -n "$found" ]; then
    echo "a Todos, Pads or Rail call by method name in rupd production code:" >&2
    echo "$found" >&2
    exit 1
fi
