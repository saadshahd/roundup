#!/usr/bin/env bash
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
dir=$(dirname "$here")
BEND=${BEND:-$dir/../.tools/bend/bin/bend}
export BEND_NO_TELEMETRY=1
laws=("$@")
[ ${#laws[@]} -ne 0 ] || laws=(m1 m4 m5 m6 m7 m9 m10 b39)
work=$(mktemp -d) || exit 1
trap 'rm -rf "$work"' EXIT
status=0

section() {
  awk -v want="$(echo "$1" | tr '[:lower:]' '[:upper:]')" '
    /^# ---- / { tag = toupper($3) }
    tag == "" || tag == want || (tag == "INV" && want ~ /^(M(1|5|6)|B39)$/) { print }' "$dir/PROOF.bend"
}

for id in "${laws[@]}"; do
  case "$id" in
    m1) location='send_auto_inv|send_live_inv|Laws\.m1_final_and_at_most_once' ;;
    m4) location='fl_go4|Laws\.m4_typed_only_grows_at_the_end' ;;
    m5) location='drop_q_inv|user_drop_inv|Laws\.m5_terminal_states_are_absorbing' ;;
    m6) location='exit_inv|Laws\.m6_no_silent_loss' ;;
    m7) location='send_ev7|Laws\.m7_receiver_gone' ;;
    m9) location='restart_replay|Laws\.m9_restart_is_a_replay' ;;
    m10) location='fgo_alive10|Laws\.m10_pending_to_idle_is_eventually_typed' ;;
    b39) location='fconfirm_inv|Laws\.b39_delivered_at_most_once' ;;
    *) echo "FAIL $id: unknown law"; status=1; continue ;;
  esac
  w=$work/$id
  mkdir "$w" || exit 1
  if ! cp "$dir/LAWS.bend" "$dir/spec.bend" "$dir/model.bend" "$dir/LIB.bend" "$w/" || ! section "$id" > "$w/PROOF.bend"; then
    echo "FAIL $id: cannot prepare baseline"; status=1; continue
  fi
  awk -v id="$id" '
    /^law / { selected = ($2 ~ "^" id "_"); seen = 1 }
    !seen || selected { print }' "$dir/LAWS.bend" > "$w/LAWS.bend"
  out=$(cd "$w" && "$BEND" PROOF.bend 2>&1); rc=$?
  if [ "$rc" -ne 0 ] || ! grep -qx 'ALL PROOFS CHECK' <<<"$out" || grep -qE '^Location:|^SOME PROOFS FAIL' <<<"$out"; then
    echo "FAIL $id: unmutated baseline (bend exit $rc)"; printf '%s\n' "$out"; status=1; continue
  fi
  if [ ! -f "$here/$id.patch" ]; then
    echo "FAIL $id: missing $id.patch"; status=1; continue
  fi
  cp "$w/model.bend" "$w/baseline.bend" || exit 1
  if ! out=$(patch --batch --forward --fuzz=0 --quiet "$w/model.bend" "$here/$id.patch" 2>&1); then
    echo "FAIL $id: cannot apply $id.patch"; printf '%s\n' "$out"; status=1; continue
  fi
  if cmp -s "$w/model.bend" "$w/baseline.bend"; then
    echo "FAIL $id: patch leaves model unchanged"; status=1; continue
  fi
  out=$(cd "$w" && "$BEND" PROOF.bend 2>&1); rc=$?
  loc=$(sed -n 's/^Location: //p' <<<"$out")
  if [ "$rc" -ne 0 ] && grep -qx 'SOME PROOFS FAIL' <<<"$out" &&
     ! grep -q 'a defined name' <<<"$out" &&
     grep -qxE "($location)" <<<"$loc" && [ "$(grep -c '^Location:' <<<"$out")" = 1 ]; then
    echo "PASS $id: the mutant fails in $loc"
  else
    echo "FAIL $id: mutant rejection is missing or unrelated (bend exit $rc, location $loc)"
    printf '%s\n' "$out"; status=1
  fi
done
exit "$status"
