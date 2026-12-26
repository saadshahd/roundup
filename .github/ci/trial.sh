n=$1; T() { local s=$(date +%s.%N); "$@"; local c=$?; echo "TIME $(echo "$(date +%s.%N)-$s" | bc) s (exit $c): $*" | cut -c1-160; }
lscpu | grep "Model name"; A=17940563302
rm -rf target ~/.cargo/registry ~/.cargo/git; sync
T python3 exp/.github/ci/ranged.py $A 24 stream
du -sh target ~/.cargo/registry; T sync
python3 - <<'P'
import sys; sys.path.insert(0,'.github/ci')
import rust_state as r; r.date(r.tree(), set()); print('dated')
P
tools/sidecar/bundle.sh target/debug/sidecar --local-node | tail -3
SEL=$(python3 loop/affected.py rust-lane ci1 "")
if [ $n = 1 ]; then
  P=$RUNNER_TEMP/parts; mkdir -p $P; (cd target; find debug -type f -size +0 | sort >$P/all; find debug -type f -printf '%s %p\n' | sort -rn | awk '{m=0;for(i=1;i<6;i++)if(s[i]<s[m])m=i;s[m]+=$1+4000;print $2 >"'$P'/l" m}')
  for l in 1 3; do for m in 0 1 2 3 4 5; do tar -cf - -C target -T $P/l$m | zstd -q -$l -T1 >$P/p$m.$l.zst & done; wait; ls -l $P/*.$l.zst | awk '{s+=$5}END{print "level '$l' MB",s/1e6}'
  rm -rf un; mkdir un; sync; echo 3 | sudo tee /proc/sys/vm/drop_caches >/dev/null
  cat $P/p*.$l.zst >/dev/null
  T bash -c "for m in 0 1 2 3 4 5; do zstd -dcq $P/p\$m.$l.zst | tar -x -C un & done; wait"; done; rm -rf un $P
fi
if [ $n = 2 ]; then rm -rf target/debug/incremental; export CARGO_INCREMENTAL=0; else export CARGO_INCREMENTAL=1; fi
B() { T cargo nextest run $SEL --profile ci1 --no-run --timings 2>&1 | grep -vE "Compiling|^$" | tail -5
 grep -oE '"name":"[^"]*","version":"[^"]*","mode":"[^"]*","target":"[^"]*",("features":\[[^]]*\],)?"start":[0-9.]*,"duration":[0-9.]*' target/cargo-timings/cargo-timing.html | sed -E 's/"[a-z]*"://g' | awk -F, '{print $NF, $0}' | sort -rn | head -${1:-12}; }
echo "== links only"; B; for c in rupd agents contracts; do echo "== $c changed"; echo "// x" >>crates/$c/src/lib.rs; B 14; done
