set -x; n=$1; T() { local s=$(date +%s.%N); "$@"; local c=$?; echo "TIME $(echo "$(date +%s.%N)-$s" | bc) s (exit $c): $*" | cut -c1-200; }
lscpu | grep -E "Model name|^CPU\(s\)"; df -h / /mnt; free -g | head -2; which azcopy aria2c mold lld zstd
A=17940563302
if [ $n = 1 ]; then
  T python3 exp/.github/ci/ranged.py $A 1 raw; T python3 exp/.github/ci/ranged.py $A 8 raw; T python3 exp/.github/ci/ranged.py $A 24 raw
  T sh -c "gh api repos/$GITHUB_REPOSITORY/actions/artifacts/$A/zip >$RUNNER_TEMP/a.zip"; T sync; rm $RUNNER_TEMP/a.zip
fi
T python3 exp/.github/ci/ranged.py $A 16 stream
python3 - <<'P'
import sys,json,os; sys.path.insert(0,'.github/ci')
import rust_state as r; r.date(r.tree(), set()); print('dated')
P
sudo apt-get install -y -qq strace >/dev/null 2>&1 & 
curl -LsSf https://get.nexte.st/0.9/linux | tar zxf - -C ~/.cargo/bin; mkdir -p ~/.cache/roundup
tools/ghostty-vt/ci-stage.sh | tail -3; T tools/sidecar/bundle.sh target/debug/sidecar --local-node | tail -3
SEL=$(python3 loop/affected.py rust-lane ci1 "")
if [ $n = 2 ]; then rm -rf target/debug/incremental; export CARGO_INCREMENTAL=0; else export CARGO_INCREMENTAL=1; fi
T cargo nextest run $SEL --profile ci1 --no-run 2>&1 | tail -4
echo "// x" >>crates/rupd/src/lib.rs; T cargo nextest run $SEL --profile ci1 --no-run 2>&1 | tail -6
echo "// x" >>crates/agents/src/lib.rs; T cargo nextest run $SEL --profile ci1 --no-run 2>&1 | tail -12
echo "// x" >>crates/contracts/src/lib.rs; T cargo nextest run $SEL --profile ci1 --no-run --timings 2>&1 | tail -4
grep -oE '"name":"[^"]*","version":"[^"]*","mode":"[^"]*","target":"[^"]*","start":[0-9.]*,"duration":[0-9.]*' target/cargo-timings/cargo-timing.html | sed 's/"[a-z]*"://g' | sort -t, -k6 -n -r | head -40
