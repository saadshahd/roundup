#!/usr/bin/env bash
set -uo pipefail
sim=$1 out=$2 first=$3 days=$4 status=0
stories=(wakes night ended_wait questions ask_user queue urgent digests many by_hand ask_bar todos hand_over removed)
for story in "${stories[@]}"; do
  printf '%s\n' "== $story"
  "$sim" search --scenario "$story" --faults kill-before,quit --seeds "$first..$((first + days))" --jobs "$(nproc)" --out "$out/$story" || status=1
done
exit "$status"
