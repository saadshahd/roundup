#!/usr/bin/env bash
set -euo pipefail
api="repos/$GITHUB_REPOSITORY"
id="$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT"
red() { gh api --paginate "$api/commits/$SHA/check-runs?check_name=check&filter=all&per_page=100" \
  --jq ".check_runs[] | select(.app.slug == \"github-actions\" and (.external_id // \"\" | startswith(\"$GITHUB_RUN_ID-\")) and .conclusion == \"failure\") | [.id, .external_id] | @tsv"; }
case "${1:?report or end}" in
  report)
    if red | cut -f2 | grep -qx "$id"; then exit 0; fi
    gh api -X POST "$api/check-runs" -f name=check -f head_sha="$SHA" -f status=completed -f conclusion=failure \
      -f external_id="$id" -f details_url="$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID" \
      -f "output[title]=$LANE failed" \
      -f "output[summary]=The first failed lane of this run: $LANE. The run's other lanes run to their end." >/dev/null
    ;;
  end)
    red | cut -f1 | while read -r run; do
      now=$(gh api -X PATCH "$api/check-runs/$run" -f conclusion=neutral -f "output[title]=Superseded" \
        -f "output[summary]=A later attempt of this run passed." --jq .conclusion)
      echo "check run $run is now $now"
      [ "$now" = neutral ] || { echo "::error::check run $run stayed $now; a red run would block merge"; exit 1; }
    done
    ;;
esac
