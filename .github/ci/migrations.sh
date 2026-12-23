#!/usr/bin/env bash
set -eo pipefail
guard=tools/migrations/guard.py
if [ -n "$BASE" ]; then
  base=$(git rev-parse --verify "$BASE^{commit}")
  if git cat-file -e "$base:tools/migrations/guard.py" 2>/dev/null; then
    trusted=$(mktemp -d)
    git show "$base:tools/migrations/guard.py" > "$trusted/guard.py"
    git show "$base:tools/migrations/recorded.json" > "$trusted/recorded.json"
    guard="$trusted/guard.py"
  fi
fi
python3 "$guard" "$BASE"
[ -n "$BASE" ] && git diff --quiet "$BASE" -- tools/migrations/ || python3 tools/migrations/guard.test.py
