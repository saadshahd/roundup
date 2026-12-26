#!/usr/bin/env bash
# Rebuilds a PR's merge commit ($1) as it would be with this branch's check files on main, on a first parent that has them too,
# so `HEAD^1` still differs by the PR's own change alone. Fixed dates give every job of a run the same commits.
set -euo pipefail
export GIT_AUTHOR_NAME=check GIT_AUTHOR_EMAIL=check@localhost GIT_AUTHOR_DATE='2026-01-01T00:00:00Z'
export GIT_COMMITTER_NAME=check GIT_COMMITTER_EMAIL=check@localhost GIT_COMMITTER_DATE='2026-01-01T00:00:00Z'
ours=$GITHUB_SHA
gh api "repos/$GITHUB_REPOSITORY/compare/main...$ours" --jq '.files[] | .filename, (.previous_filename // empty)' >"$RUNNER_TEMP/check-files"
git fetch --quiet --no-tags --depth=2 origin "$1"
[ "$(git rev-list --parents -n 1 "$1" | wc -w)" -eq 3 ] || { echo "::error::$1 is not a merge commit"; exit 1; }

with_check_files() {
  export GIT_INDEX_FILE="$RUNNER_TEMP/index-$1"
  git read-tree "$1"
  while IFS= read -r path; do
    entry=$(git ls-tree "$ours" -- "$path")
    git update-index --force-remove -- "$path"
    [ -z "$entry" ] || git update-index --index-info <<<"$entry"
  done <"$RUNNER_TEMP/check-files"
  git write-tree
  rm "$GIT_INDEX_FILE"
}

base=$(git commit-tree -m base "$(with_check_files "$1^1")")
head=$(git commit-tree -m head -p "$base" "$(with_check_files "$1")")
git checkout --quiet --detach "$head"
git diff --shortstat HEAD^1 HEAD
[ -z "${PR:-}" ] || {
  end=$(cat /proc/sys/kernel/random/uuid)
  echo "HEAD_SHA=$(git rev-parse "$1^2")"
  echo "BASE_SHA=$(git rev-parse "$1^1")"
  echo "PR_BODY<<$end"
  gh api "repos/$GITHUB_REPOSITORY/pulls/$PR" --jq '.body // ""'
  echo "$end"
} >>"$GITHUB_ENV"
