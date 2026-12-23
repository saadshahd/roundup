#!/bin/bash
set -eo pipefail
sha=${GITHUB_SHA:0:7}
title="Red main: check $sha"
since=$(date -u +%Y-%m-%dT%H:%M:%SZ)
gh workflow run check.yml --ref main
id=
for _ in $(seq 30); do
  sleep 10
  id=$(gh run list --workflow check.yml --branch main --event workflow_dispatch --limit 1 \
--json databaseId,createdAt --jq "map(select(.createdAt >= \"$since\")) | .[0].databaseId // empty")
  [ -z "$id" ] || break
done
[ -n "$id" ] || { echo "::error::the rerun of check did not start"; exit 1; }
if gh run watch "$id" --interval 60 --exit-status >/dev/null; then
  echo "The nightly was red and its rerun $id was green: nothing filed." >>"$GITHUB_STEP_SUMMARY"
  exit 0
fi
open=$(gh issue list --state open --search "\"$title\" in:title" --json title --jq "[.[] | select(.title == \"$title\")] | length")
[ "$open" = 0 ] || exit 0
jobs=$(gh run view "$GITHUB_RUN_ID" --json jobs --jq '[.jobs[] | select(.conclusion == "failure") | "- " + .name] | join("\n")')
gh issue create --title "$title" --label loop:work --body "$(printf '%s\n' \
  "\`main\` is red: the nightly \`check\` failed on $sha and again on its rerun. Repair the cause by a PR; never revert the merge or weaken a test." \
  '' 'Failing jobs:' "$jobs" '' "Run: $GITHUB_SERVER_URL/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID" '' \
  'Scenarios: L123' \
  "Specification: [scenarios/loop-rules.md]($GITHUB_SERVER_URL/$GITHUB_REPOSITORY/blob/main/scenarios/loop-rules.md)" \
  "Key: red-main-check-$sha" 'Priority: 0' 'Mode: implement')"
gh workflow run build.yml --ref main
