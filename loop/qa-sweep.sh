#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
head=$(git rev-parse HEAD)
if [[ ${QA_SWEEP_TEST_MODE:-0} != 1 && $head != $(git rev-parse origin/main) ]]; then
  printf 'L52: checkout is not origin/main; sweep the latest main\n' >&2
  exit 1
fi
if [[ ${QA_SWEEP_TEST_MODE:-0} != 1 && -n ${QA_SWEEP_URL:-} ]]; then
  printf 'L52: alternate URL is for test mode only\n' >&2
  exit 1
fi
started=$(date -u +%Y-%m-%dT%H:%M:%SZ)
out=${QA_SWEEP_OUT:-loop/out/qa}
port=${QA_SWEEP_PORT:-5199}
url=${QA_SWEEP_URL:-http://localhost:$port/harness.html?seed=tree-40&items=1}
browser_name="l52-$$"
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
shots="$out/sweep-$(date -u +%Y%m%dT%H%M%SZ)-$$"
mkdir -p "$shots"
: > "$work/findings"
: > "$work/viewports"
: > "$work/scenarios"
server_pid=
opened=0
complete=false
finding_count=0

record_finding() {
  finding_count=$((finding_count + 1))
  jq -nc \
    --arg id "l52-$(date -u +%Y%m%dT%H%M%S)-$$-$finding_count" \
    --arg text "$1" \
    --arg at "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
    '{id:$id,text:$text,at:$at,scenario:null,test:null}' >> "$work/findings"
  printf 'L52: %s\n' "$1" >&2
}

fail() {
  record_finding "$1"
  exit 1
}

finish() {
  code=$?
  trap - EXIT
  if (( opened )); then agent-browser --session "$browser_name" close >/dev/null 2>&1 || true; fi
  if [[ -n $server_pid ]]; then
    kill -TERM -- "-$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
    for _ in {1..10}; do
      if ! curl -fsS --max-time 1 "$url" >/dev/null 2>&1; then break; fi
      sleep 0.1
    done
    if curl -fsS --max-time 1 "$url" >/dev/null 2>&1; then
      record_finding "harness listener survived cleanup on port $port"
      code=1
    fi
  fi
  record="$out/sweep-$(date -u +%Y%m%dT%H%M%SZ)-$$.json"
  jq -n \
    --arg head "$head" --arg started "$started" --argjson complete "$complete" \
    --slurpfile viewports "$work/viewports" \
    --slurpfile scenarios "$work/scenarios" \
    --slurpfile findings "$work/findings" \
    '{head:$head,started:$started,complete:$complete,viewports:$viewports,scenarios:$scenarios,findings:$findings}' > "$record"
  rm -rf "$work"
  printf 'L52 record: %s\n' "$record"
  exit "$code"
}
trap finish EXIT

if [[ -z ${QA_SWEEP_URL:-} ]]; then
  if curl -fsS --max-time 2 "$url" >/dev/null 2>&1; then
    fail "port $port already answers before just harness starts"
  fi
  python3 -c 'import os, sys; os.setsid(); os.execvp("just", ["just", "harness", "tree-40", sys.argv[1]])' "$port" > "$work/harness.log" 2>&1 &
  server_pid=$!
  ready=0
  for _ in {1..40}; do
    if curl -fsS --max-time 1 "$url" >/dev/null 2>&1; then ready=1; break; fi
    if ! kill -0 "$server_pid" 2>/dev/null; then break; fi
    sleep 0.25
  done
  if (( !ready )); then
    cat "$work/harness.log" >&2
    fail "just harness did not answer on port $port"
  fi
fi

browser() { agent-browser --session "$browser_name" "$@"; }
browser open "$url" >/dev/null || fail "agent-browser could not open $url"
opened=1
browser set media light reduced-motion >/dev/null || fail "agent-browser could not set reduced motion"
browser wait --fn 'document.querySelector("[aria-label=Rail]") && document.querySelector("[aria-label=Todos]")' >/dev/null || fail "harness did not render Rail and Shelf"

geometry='(() => {
  const unmodifiedPaint = element => {
    for (let node = element; node; node = node.parentElement) {
      const style = getComputedStyle(node);
      if (style.clipPath !== "none" || (style.maskImage && style.maskImage !== "none") || (style.filter && style.filter !== "none")) return false;
    }
    return true;
  };
  const box = element => { const r = element.getBoundingClientRect(); return {left:r.left,right:r.right,width:r.width,top:r.top,bottom:r.bottom,height:r.height,visible:element.checkVisibility({checkOpacity:true,checkVisibilityCSS:true}) && unmodifiedPaint(element)}; };
  const rail = document.querySelector("[aria-label=Rail]");
  const centre = document.querySelector("[aria-label=Centre]");
  const shelf = document.querySelector("section.shelf");
  // PA8: a Pad opens in the Pad centre; a Todo opens in the Drawer.
  const items = [...document.querySelectorAll("[aria-label=Drawer], section.pad-centre")];
  const item = items.find(element => !element.hasAttribute("inert")) ?? null;
  const overflow = [];
  if (document.documentElement.scrollWidth > innerWidth + 1) overflow.push("document wider than viewport");
  for (const [name, element] of [["Rail",rail],["centre",centre],["Shelf",shelf]]) {
    if (element && box(element).width > innerWidth + 1) overflow.push(name + " wider than viewport");
  }
  const closedItemVisible = items.some(element => element !== item && (() => { const r = box(element); return r.width > 0 && r.height > 0 && r.left < innerWidth - 1 && r.right > 1 && r.top < innerHeight - 1 && r.bottom > 1; })());
  if (closedItemVisible) overflow.push("closed item remains on-screen");
  if (item) {
    const r = box(item);
    if (r.width <= 0 || r.height <= 0 || r.right > innerWidth + 1 || r.left < -1 || r.bottom > innerHeight + 1 || r.top < -1) overflow.push("item outside viewport");
  }
  return {
    blank: !rail || !centre || !shelf || !document.body.innerText.trim(),
    viewport:{width:innerWidth,height:innerHeight},
    boxes:{rail:rail && box(rail),centre:centre && box(centre),shelf:shelf && box(shelf)},
    overflow,
    item:item && box(item),
    closedItemVisible
  };
})()'

# A box is unmoved when each edge stays within a pixel of the one measured with the workspace.
box_defs='def near($a;$b): (($a-$b)|abs) <= 1; def same($a;$b): near($a.left;$b.left) and near($a.top;$b.top) and near($a.width;$b.width) and near($a.height;$b.height); def onscreen($w;$h): .width > 0 and .height > 0 and .left < $w and .right > 0 and .top < $h and .bottom > 0;'

measure() {
  label=$1 width=$2 height=$3 open=$4
  screenshot="$shots/$label-${width}x$height.png"
  browser screenshot "$screenshot" >/dev/null || fail "agent-browser screenshot failed for $label at ${width}×${height}"
  [[ -s $screenshot ]] || fail "agent-browser wrote no screenshot for $label at ${width}×${height}"
  metrics=$(browser --json eval "$geometry" | jq -e '.data.result') || fail "agent-browser geometry failed for $label at ${width}×${height}"
  jq -e '.overflow | type == "array"' <<< "$metrics" >/dev/null || fail "agent-browser returned no overflow boxes for $label"
  jq -e --argjson width "$width" --argjson height "$height" '.viewport == {width:$width,height:$height}' <<< "$metrics" >/dev/null || fail "viewport was not ${width}×${height} for $label"
  if [[ $(jq -r '.blank' <<< "$metrics") == true ]]; then fail "blank page at ${width}×${height}"; fi
  actual=$(jq -r '.item != null' <<< "$metrics")
  if [[ $actual != "$open" ]]; then fail "item state missing for $label at ${width}×${height}"; fi
  if [[ $open == false ]]; then
    if ! jq -e --argjson width "$width" --argjson height "$height" "$box_defs"'[.boxes.rail,.boxes.centre,.boxes.shelf] | all(.visible == true and onscreen($width;$height))' <<< "$metrics" >/dev/null; then
      record_finding "$label at ${width}×${height}: Rail, centre or Shelf is hidden or outside the viewport"
    fi
    baseline_boxes=$(jq -c '.boxes' <<< "$metrics")
  else
    # U7638a: an open Todo or Pad fills the main area where the Terminal was, and the Terminal stays under it, hidden, at its size.
    if ! jq -e --argjson base "$baseline_boxes" "$box_defs"'.item as $d | $base.centre as $c | $d.visible == true and near($d.left;$c.left) and near($d.right;$c.right) and near($d.top;$c.top) and $d.bottom <= $c.bottom + 1' <<< "$metrics" >/dev/null; then
      record_finding "$label at ${width}×${height}: the item does not fill the main area where the Terminal was (U7638a)"
    fi
    if [[ $(jq -r '.boxes.centre.visible' <<< "$metrics") != false ]]; then
      record_finding "$label at ${width}×${height}: the Terminal is still shown while the item is open (U7638a)"
    fi
    if ! jq -e --argjson base "$baseline_boxes" "$box_defs"'same(.boxes.centre; $base.centre)' <<< "$metrics" >/dev/null; then
      record_finding "$label at ${width}×${height}: the Terminal moved or was resized under the item (U7638a)"
    fi
    # U111: no Drawer moves the layout, so the Rail and the Shelf stay visible where they were.
    if ! jq -e --argjson width "$width" --argjson height "$height" --argjson base "$baseline_boxes" "$box_defs"'.boxes | ([.rail,.shelf] | all(.visible == true and onscreen($width;$height))) and same(.rail; $base.rail) and same(.shelf; $base.shelf)' <<< "$metrics" >/dev/null; then
      record_finding "$label at ${width}×${height}: the Rail or Shelf moved or is hidden while the item is open (U111)"
    fi
  fi
  while IFS= read -r defect; do
    [[ -z $defect ]] || record_finding "$label at ${width}×${height}: $defect"
  done < <(jq -r '.overflow[]' <<< "$metrics")
}

verify_closed() {
  label=$1 width=$2 height=$3
  metrics=$(browser --json eval "$geometry" | jq -e '.data.result') || fail "agent-browser geometry failed after closing $label at ${width}×${height}"
  if [[ $(jq -r '.closedItemVisible' <<< "$metrics") != false ]]; then
    record_finding "$label at ${width}×${height}: the closed item remains on-screen (U7638a)"
  fi
  if ! jq -e --argjson base "$baseline_boxes" "$box_defs"'.boxes.centre as $now | $now.visible == true and same($now; $base.centre)' <<< "$metrics" >/dev/null; then
    record_finding "$label at ${width}×${height}: the Terminal did not return where it was after the item closed (U7638a)"
  fi
}

for size in 1280x400 1280x800; do
  width=${size%x*}
  height=${size#*x}
  browser set viewport "$width" "$height" >/dev/null || fail "agent-browser could not set ${width}×${height}"
  measure workspace "$width" "$height" false

  # Todos may start folded (the Unassigned group, U3717, or the to-come fold): unfold whichever is there; the row wait catches a missing Todo.
  # A first mouse click on the row is lost, so the item opens by keyboard.
  browser eval '(() => { const control = document.querySelector("[aria-label=Todos] [data-shelf-group=unassigned] .shelf-group-control, [aria-label=Todos] [data-fold][aria-controls=todos-to-come]"); if (control?.getAttribute("aria-expanded") === "false") control.click(); return true; })()' >/dev/null || fail "Todos could not unfold at ${width}×${height}"
  browser wait --fn 'document.querySelector("[aria-label=Todos] [data-id=\"1\"] .todo-row-button")?.checkVisibility()' >/dev/null || fail "Todo row did not appear at ${width}×${height}"
  browser focus '[aria-label="Todos"] [data-id="1"] .todo-row-button' >/dev/null && browser press Enter >/dev/null || fail "Todo could not open at ${width}×${height}"
  browser wait --fn '!document.querySelector("[aria-label=Drawer]").hasAttribute("inert")' >/dev/null || fail "Todo did not open at ${width}×${height}"
  measure todo "$width" "$height" true
  browser click '.drawer .close' >/dev/null || fail "Todo could not close at ${width}×${height}"
  browser wait --fn 'document.querySelector("[aria-label=Drawer]").hasAttribute("inert")' >/dev/null || fail "Todo remained open at ${width}×${height}"
  verify_closed todo "$width" "$height"

  # U373: the Shelf mounts only its selected tab, so switch to Pads, then back for the next viewport.
  browser click '.shelf-tab[data-value=pads]' >/dev/null || fail "Pads tab could not open at ${width}×${height}"
  browser wait '[aria-label="Pads"]' >/dev/null || fail "Pads did not render at ${width}×${height}"
  # PA5/PA6: Pads has no Home folds; a Pad without a need shows only in the search that the "N other Pads" line opens, so open it before the row wait.
  browser eval '(() => { const line = document.querySelector("[aria-label=Pads] .pads-count-line"); if (line?.getAttribute("aria-expanded") === "false") line.click(); return true; })()' >/dev/null || fail "Pads search could not open at ${width}×${height}"
  browser wait --fn 'document.querySelector("[aria-label=Pads] [data-pad=\"pad-3\"] .pad-name")?.checkVisibility()' >/dev/null || fail "Pad row did not appear at ${width}×${height}"
  browser scrollintoview '[aria-label="Pads"] [data-pad="pad-3"] .pad-name' >/dev/null || fail "Pad row could not be reached at ${width}×${height}"
  browser focus '[aria-label="Pads"] [data-pad="pad-3"] .pad-name' >/dev/null && browser press Enter >/dev/null || fail "Pad could not open at ${width}×${height}"
  browser wait --fn '!document.querySelector("section.pad-centre").hasAttribute("inert")' >/dev/null || fail "Pad did not open at ${width}×${height}"
  measure pad "$width" "$height" true
  browser click '.pad-spine' >/dev/null || fail "Pad could not close at ${width}×${height}"
  browser wait --fn 'document.querySelector("section.pad-centre").hasAttribute("inert")' >/dev/null || fail "Pad remained open at ${width}×${height}"
  verify_closed pad "$width" "$height"
  browser click '.shelf-tab[data-value=todos]' >/dev/null || fail "Todos tab could not open at ${width}×${height}"
  browser wait '[aria-label="Todos"]' >/dev/null || fail "Todos did not render at ${width}×${height}"
  jq -nc --arg size "${width}×${height}" '$size' >> "$work/viewports"
done

for id in L52 U15 U20 U111 U7638a; do jq -nc --arg id "$id" '$id' >> "$work/scenarios"; done
printf 'l52_two_viewports_and_each_drawer_passed: %s findings\n' "$finding_count"
# L66: every viewport and item was checked; a fail() before this line leaves the record incomplete.
complete=true
if (( finding_count )); then exit 1; fi
