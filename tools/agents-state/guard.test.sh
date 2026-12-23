#!/usr/bin/env bash
set -euo pipefail
guard=$(cd "$(dirname "$0")" && pwd)/guard.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/crates/agents/src"
lib=$tmp/crates/agents/src/lib.rs
fail() { echo "FAIL: $*" >&2; exit 1; }
echo '    runs: Mutex<HashMap<AgentId, Agent>>,' > "$lib"
"$guard" "$tmp" || fail "one field exits $?"
echo '    waits: Mutex<HashMap<AgentId, Wait>>,' >> "$lib"
if "$guard" "$tmp" 2>/dev/null; then fail "two fields pass"; fi
echo '    other: u8,' > "$lib"
if "$guard" "$tmp" 2>/dev/null; then fail "no field passes"; fi
