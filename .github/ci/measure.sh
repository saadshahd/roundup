#!/usr/bin/env bash
set -euo pipefail

out=$(mkdir -p "$1" && cd "$1" && pwd)
read -ra words <<<"$MEASURE"
summary=${GITHUB_STEP_SUMMARY:-/dev/stdout}
failed=0

wants() { [[ " ${words[*]} " == *" $1 "* ]]; }

took() { echo "$1 took $((SECONDS - $2)) s" | tee -a "$out/times.txt" "$summary"; }

reading() {
    local name=$1 status=0 began=$SECONDS
    shift
    "$@" >"$out/$name.log" 2>&1 || status=$?
    [ "$status" = 0 ] || failed=1
    { echo "### $name (exit $status)"; echo '```'; tail -n 40 "$out/$name.log"; echo '```'; } | tee -a "$summary"
    took "$name" "$began"
}

machine() {
    sw_vers
    sysctl -n machdep.cpu.brand_string hw.ncpu hw.memsize
    csrutil status || true
    system_profiler SPDisplaysDataType
    pmset -g | grep -i lowpower || true
}

build() {
    local name=$1 app=${APP_FEATURES:-} daemon=${DAEMON_FEATURES:-} began=$SECONDS
    shift
    local dist=$PWD/target/dist-$name
    env "$@" pnpm --filter desktop exec vite build --outDir "$dist" --emptyOutDir
    TAURI_CONFIG=$(jq -nc --arg dist "$dist" '{build: {frontendDist: $dist}, app: {windows: [{title: "roundup", alwaysOnTop: true, visibleOnAllWorkspaces: true}]}}') \
        cargo build --release -p desktop --features "custom-protocol$app" --target-dir target/measured
    cargo build --release -p rupd ${daemon:+--features "$daemon"} --target-dir target/measured
    cargo build --release -p rup --target-dir target/measured
    [ -z "$daemon" ] || otool -L target/measured/release/rupd | grep libghostty-vt
    [ -z "$app" ] || otool -L target/measured/release/roundup | grep libghostty-vt
    mkdir -p "target/apps/$name"
    cp target/measured/release/{roundup,rupd,rup} "target/apps/$name/"
    [ ! -d target/measured/release/sidecar ] || cp -R target/measured/release/sidecar "target/apps/$name/"
    took "build $name" "$began"
}

flood_processes() {
    ps -Ao pid=,time=,comm= | awk '{ pid = $1; time = $2; sub(".*/", "") }
        /(^|[ ])(yes|rupd|roundup|herdr-core|perf-keystroke|WindowServer|com\.apple\.WebKit\.[A-Za-z]+)$/ { print pid, time, $NF }'
}

cpu_times() {
    while sleep 5; do
        date -u +%T
        uptime
        flood_processes
    done
}

profile() {
    local name=$1 pid process
    until pgrep -x yes >/dev/null; do sleep 1; done
    sleep 5
    while read -r pid _ process; do
        sudo sample "$pid" 3 -file "$out/$name-$process-$pid.txt" >/dev/null 2>&1 &
    done <<<"$(flood_processes)"
    wait
}

flood_of() {
    local name=$1 app=$2 watcher
    cpu_times >"$out/$name-cpu.txt" &
    watcher=$!
    reading "$name" ./target/release/perf-keystroke --flood --app "$app" --out "$out/$name.json"
    kill "$watcher"
    profile "$name" &
    watcher=$!
    reading "$name-profiled" ./target/release/perf-keystroke --flood --app "$app" --out "$out/$name-profiled.json"
    kill "$watcher" 2>/dev/null || true
}

footprint_of() {
    local dir=$out/$1 app=$2
    shift 2
    mkdir -p "$dir"
    reading "$(basename "$dir")" ./target/release/perf-footprint --drive --detail --app "$app" \
        --evidence "$dir" --out "$dir/web.txt" "$@"
}

footprints() {
    local name=$1 app=$2 agents terminals traffic
    while read -r agents terminals traffic; do
        footprint_of "$name-a$agents-t$terminals-k$traffic" "$app" \
            --agents "$agents" --terminals "$terminals" --traffic-kib "$traffic"
    done <<<$'0 0 0\n0 8 0\n0 8 2048\n10 0 0\n10 10 0\n10 10 2048'
}

memory() {
    local suffix=$1 app=$2
    shift 2
    if wants "footprint$suffix" || wants "soak$suffix"; then
        build "$app" "$@"
        if wants "footprint$suffix"; then footprints "footprint$suffix" "target/apps/$app/roundup"; fi
        if wants "soak$suffix"; then footprint_of "soak$suffix" "target/apps/$app/roundup" --soak-minutes 20; fi
    fi
}

reading machine machine
command -v herdr-core || curl -fsSL https://releases.herdr.dev/core/install.sh | sh
export PATH=$HOME/.local/bin:$PATH
herdr-core --version

if [ "$MEASURE" != gpu-tests ]; then
    began=$SECONDS
    cargo build --release -p perf
    took "build perf" "$began"
fi

if wants gpu-tests; then
    eval "$(tools/ghostty-vt/ci-stage.sh | sed -n 's/^\(GHOSTTY[A-Z_]*=\)/export \1/p')"
    export DYLD_LIBRARY_PATH=$GHOSTTY_VT_LIB_DIR
    reading gpu-clippy cargo clippy --all-targets -p desktop -p native -p gpu-terminal-engine -p gpu-renderer --features desktop/gpu-terminal -- -D warnings
    reading gpu-tests cargo test --no-fail-fast -p desktop --lib --features gpu-terminal gpu_terminal
    reading gpu-engine-tests cargo test --no-fail-fast -p native -p gpu-terminal-engine -p gpu-renderer --features native/gpu-terminal
fi
if wants keystroke; then
    build keystroke VITE_ROUNDUP_PERF=1
    for i in 1 2; do reading "keystroke-$i" ./target/release/perf-keystroke --app target/apps/keystroke/roundup --out "$out/keystroke-$i.json"; done
fi
if wants gpu; then
    APP_FEATURES=,gpu-terminal build gpu VITE_ROUNDUP_PERF=1 VITE_ROUNDUP_PERF_GPU=1 VITE_ROUNDUP_GPU_TERMINAL=1
    for i in 1 2; do reading "gpu-$i" ./target/release/perf-keystroke --app target/apps/gpu/roundup --out "$out/gpu-$i.json"; done
fi
if wants flood; then
    build flood VITE_ROUNDUP_PERF=1 VITE_ROUNDUP_PERF_WORKLOAD=flood
    flood_of flood target/apps/flood/roundup
fi
memory "" plain
APP_FEATURES=,gpu-terminal memory -gpu plain-gpu VITE_ROUNDUP_GPU_TERMINAL=1
if wants one; then
    DAEMON_FEATURES=ghostty-vt build one VITE_ROUNDUP_PERF=1 VITE_ROUNDUP_ONE_ENGINE=1
    for i in 1 2; do reading "one-$i" ./target/release/perf-keystroke --app target/apps/one/roundup --out "$out/one-$i.json"; done
fi
if wants one-flood; then
    DAEMON_FEATURES=ghostty-vt build one-flood VITE_ROUNDUP_PERF=1 VITE_ROUNDUP_PERF_WORKLOAD=flood VITE_ROUNDUP_ONE_ENGINE=1
    flood_of one-flood target/apps/one-flood/roundup
fi
DAEMON_FEATURES=ghostty-vt memory -one plain-one VITE_ROUNDUP_ONE_ENGINE=1
if wants bundle; then
    just app-bundle-web
    triple=$(rustc -vV | sed -n 's/^host: //p')
    cargo build --locked --release --target "$triple" -p rupd --features ghostty-vt
    cargo build --locked --release --target "$triple" -p rup
    otool -L "target/$triple/release/rupd" | grep libghostty-vt
    "target/$triple/release/rup" --help >/dev/null
    reading bundle env APP_BUNDLE_BUILT=1 just app-bundle source
    ditto -c -k --keepParent target/*/release/bundle/macos/*.app "$out/roundup-one-engine.zip"
fi
if wants sessions; then reading sessions python3 .github/ci/sessions.py 30; fi
if wants screen; then screencapture -x "$out/screen.png" || true; fi

exit "$failed"
