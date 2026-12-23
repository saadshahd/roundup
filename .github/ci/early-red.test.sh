#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/bin"
cat >"$work/runs.json" <<'J'
[{"id":1,"name":"check","external_id":"100-1","conclusion":"failure","completed_at":"2026-01-01T00:01:00Z","app":{"slug":"github-actions"}},
 {"id":2,"name":"check","external_id":"job-1","conclusion":"failure","completed_at":"2026-01-01T00:02:00Z","app":{"slug":"github-actions"}},
 {"id":3,"name":"check","external_id":"100-2","conclusion":"failure","completed_at":"2026-01-01T00:03:00Z","app":{"slug":"github-actions"}},
 {"id":4,"name":"check","external_id":"200-1","conclusion":"failure","completed_at":"2026-01-01T00:04:00Z","app":{"slug":"github-actions"}},
 {"id":5,"name":"check","external_id":"job-2","conclusion":"success","completed_at":"2026-01-01T00:05:00Z","app":{"slug":"github-actions"}}]
J
cat >"$work/bin/gh" <<'G'
#!/usr/bin/env bash
method=GET jq_expr=.
while [ $# -gt 0 ]; do
  case "$1" in
    -X) method="$2"; shift ;;
    --jq) jq_expr="$2"; shift ;;
    repos/*) url="$1" ;;
  esac
  shift
done
if [ "$method" = PATCH ]; then
  echo "${url##*/}" >>"$FAKE_PATCHED"
  echo '{"conclusion":"neutral"}' | jq -r "$jq_expr"
elif [[ "$url" == *filter=all* ]]; then
  jq "{check_runs: .}" "$FAKE_RUNS" | jq -r "$jq_expr"
else
  jq '{check_runs: [group_by(.name)[] | max_by(.completed_at)]}' "$FAKE_RUNS" | jq -r "$jq_expr"
fi
G
chmod +x "$work/bin/gh"

: >"$work/patched"
PATH="$work/bin:$PATH" FAKE_RUNS="$work/runs.json" FAKE_PATCHED="$work/patched" \
  GH_TOKEN=x SHA=abc GITHUB_REPOSITORY=o/r GITHUB_RUN_ID=100 GITHUB_RUN_ATTEMPT=3 bash "$here/early-red.sh" end >/dev/null

got="$(sort -n "$work/patched" | tr '\n' ' ')"
[ "$got" = "1 3 " ] || { echo "end set check runs [$got] to neutral; want [1 3 ]: both red runs of run 100, none of run 200 or a job" >&2; exit 1; }
