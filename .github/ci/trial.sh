n=$1; T() { local s=$(date +%s.%N); "$@"; local c=$?; echo "TIME $(echo "$(date +%s.%N)-$s" | bc) s (exit $c): $*" | cut -c1-160; }
[ $n = 1 ] && P=ci1 || P=ci2; export CARGO_INCREMENTAL=1
IMG=$RUNNER_TEMP/trial-$n.sqfs
SEL=$(python3 loop/affected.py rust-lane $P "")
B() { T cargo nextest run $SEL --profile $P --no-run 2>&1 | grep -E "^ *(Finished|TIME|error)"; }
if [ $2 = pack ]; then
  lscpu | grep "Model name"; tools/sidecar/bundle.sh target/debug/sidecar --local-node | tail -3
  if [ $n = 1 ]; then A=17940563302; else A=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/52020223283/artifacts?per_page=100" --jq '.artifacts[]|select(.name|startswith("rust-state-rust2-"))|.id'); fi
  mv target/debug/sidecar $RUNNER_TEMP/sidecar; rm -rf target ~/.cargo/registry ~/.cargo/git
  T python3 exp/.github/ci/ranged.py $A 24 stream
  rm -rf target/debug/sidecar; mv $RUNNER_TEMP/sidecar target/debug/sidecar
  python3 -c "import sys; sys.path.insert(0,'.github/ci'); import rust_state as r; r.date(r.tree(), set())"
  echo "== links only"; B; du -sh target; find target -type f -perm -u+x ! -name '*.so' -size +1M -printf '%s\n' | awk '{s+=$1}END{print "programs MB",s/1e6,NR}'
  which mksquashfs || { sudo apt-get install -y squashfs-tools >/dev/null 2>&1 || { sudo apt-get update >/dev/null; sudo apt-get install -y squashfs-tools >/dev/null; }; }
  T mksquashfs target $IMG -comp zstd -Xcompression-level 3 -b 256K -no-progress -no-xattrs | grep -E "Filesystem size|TIME"; ls -l $IMG
else
  rm -rf target; rm -f $IMG; sync; echo 3 | sudo tee /proc/sys/vm/drop_caches >/dev/null
  t0=$(date +%s.%N)
  U=$(curl -s -o /dev/null -w '%{redirect_url}' -H "Authorization: Bearer $GH_TOKEN" https://api.github.com/repos/$GITHUB_REPOSITORY/actions/artifacts/$ART/zip)
  T aria2c -q -x16 -s16 -k16M --file-allocation=none -d $RUNNER_TEMP -o trial-$n.sqfs "$U"
  L=$RUNNER_TEMP/low; mkdir -p $L $RUNNER_TEMP/up $RUNNER_TEMP/work target
  sudo mount -t squashfs -o loop,ro $IMG $L && sudo mount -t overlay overlay -o lowerdir=$L,upperdir=$RUNNER_TEMP/up,workdir=$RUNNER_TEMP/work target
  echo "FETCHED in $(echo "$(date +%s.%N)-$t0" | bc) s"; ls target | head; df -h / | tail -1
  echo "== nothing changed"; B
  for c in rupd agents contracts; do echo "== $c changed"; echo "// x" >>crates/$c/src/lib.rs; B; du -sh $RUNNER_TEMP/up; free -m | sed -n 2p; done
fi
