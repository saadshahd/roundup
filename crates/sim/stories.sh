#!/usr/bin/env bash
set -uo pipefail
export sim=$1
one() {
  local out
  out=$("$sim" run --scenario "$1" --seed "$2" --at "$4" --fault "$3" 2>&1)
  grep -q BROKEN <<<"$out" && printf 'PROBE %s seed %s %s at %s: %s\n' "$1" "$2" "$3" "$4" "$(grep -m1 BROKEN <<<"$out")"
  grep -qE 'effects' <<<"$out" || printf 'PROBE-ERR %s at %s: %s\n' "$1" "$4" "$(head -3 <<<"$out")"
}
export -f one
for at in $(seq 7450 7800); do echo "many 6 quit $at"; done >"$2.runs"
for at in $(seq 5960 6320); do echo "by_hand 7 kill-before $at"; done >>"$2.runs"
xargs -P "$(nproc)" -n 4 bash -c 'one "$@"' _ <"$2.runs"
echo "PROBE done $(wc -l <"$2.runs") runs"
