#!/bin/bash
set -eo pipefail
base=
reason=
if shas=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/check.yml/runs?branch=main&event=push&status=success&per_page=50" --jq '.workflow_runs[].head_sha'); then
  for sha in $shas; do
    [ "$sha" != "$GITHUB_SHA" ] || continue
    if ! ahead=$(gh api "repos/$GITHUB_REPOSITORY/compare/$sha...$GITHUB_SHA" --jq 'select(.status == "ahead") | .ahead_by'); then
      reason="the read of the commits since $sha failed"
      break
    fi
    [ -z "$ahead" ] || { base=$sha; depth=$((ahead + 2)); break; }
  done
  [ -n "$base" ] || [ -n "$reason" ] || reason='no green main commit was found'
else
  reason='the read of past check runs failed'
fi
if [ -n "$base" ]; then
  git fetch --no-tags --depth="$depth" origin "$GITHUB_SHA"
  echo "BASE=$base" >>"$GITHUB_ENV"
fi
{
  echo "base=$base"
  echo "depth=$depth"
  echo "reason=$reason"
} >>"$GITHUB_OUTPUT"
