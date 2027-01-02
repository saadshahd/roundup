#!/usr/bin/env bash
set -uo pipefail
sim=$1 logs=$2.probe
for at in $(seq 6146 6200) $(seq 6100 6145); do
  rm -rf "$logs" "$logs.trace"
  out=$("$sim" run --scenario by_hand --seed 7 --at "$at" --fault kill-before --logs "$logs" --trace "$logs.trace" 2>&1)
  grep -q 'First repeated' <<<"$out" && break
done
echo "PROBE at $at"; echo "$out"
echo "PROBE files"; find "$logs" "$logs.trace" -type f | xargs wc -l
echo "PROBE trace"; grep -rhiE 'Rolf|Check the order numbers|stopped dead|is back' "$logs.trace" | cut -c1-260 | head -400
echo "PROBE logs"; grep -rhE 'Check the order numbers|deliver|first|note|inbox|prompt|WARN|ERROR' "$logs" | cut -c1-260 | head -500
