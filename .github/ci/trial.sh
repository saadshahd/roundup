now() { python3 -c 'import time; print(time.time())'; }
T() { local s=$(now); "$@"; local c=$?; echo "TIME $(python3 -c "import time; print(round(time.time()-$s,1))") s (exit $c): $*" | cut -c1-170; }
export CARGO_INCREMENTAL=1 R=$RUNNER_TEMP; I=$R/trial.dmg
SEL=$(python3 loop/affected.py rust-lane mac "")
B() { T cargo build --locked --workspace --bin rupd --bin rup --target-dir target/shipped 2>&1 | grep -E "^ *(TIME|error)"; T cargo nextest run $SEL --profile mac --no-run 2>&1 | grep -E "^ *(TIME|error)"; }
if [ $1 = pack ]; then
  sysctl -n machdep.cpu.brand_string hw.ncpu hw.memsize; which aria2c mksquashfs gtar zstd
  echo "== cold"; B; du -sh target; df -h . | tail -1
  T gtar -cf $R/a.tar.zst -I 'zstd -T0 -3' target; ls -l $R/a.tar.zst
  mkdir $R/x; T gtar -xf $R/a.tar.zst -I 'zstd -T0' -C $R/x; rm -rf $R/x $R/a.tar.zst
  T hdiutil create -quiet -srcfolder target -format ULFO -fs APFS -volname state $R/lzfse.dmg; ls -l $R/lzfse.dmg; rm $R/lzfse.dmg
  T hdiutil create -quiet -srcfolder target -format UDRO -fs APFS -volname state $R/raw.dmg; ls -l $R/raw.dmg; rm $R/raw.dmg
  T hdiutil create -quiet -srcfolder target -format ULFO -fs HFS+ -volname state $I; ls -l $I
else
  rm -rf target $I; sync; sudo purge; mkdir target
  s=$(now); U=$(curl -s -o /dev/null -w '%{redirect_url}' -H "Authorization: Bearer $GH_TOKEN" https://api.github.com/repos/$GITHUB_REPOSITORY/actions/artifacts/$ART/zip)
  N=$(curl -s -r 0-0 -D - -o /dev/null "$U" | tr -d '\r' | sed -n 's/^[Cc]ontent-[Rr]ange:.*\///p'); echo "size $N"
  if which aria2c; then T aria2c -q -x16 -s16 -k16M --file-allocation=none -d $R -o trial.dmg "$U"; else
    P=$((N/16+1)); T bash -c "for i in \$(seq 0 15); do curl -s -r \$((i*$P))-\$(((i+1)*$P-1)) -o $R/p\$(printf %02d \$i) '$U' & done; wait"; T bash -c "cat $R/p?? >$I"; rm $R/p??; fi
  T hdiutil attach -quiet -noverify -noautofsck -nobrowse -owners on -shadow $R/shadow -mountpoint target $I
  echo "FETCHED in $(python3 -c "import time; print(round(time.time()-$s,1))")"; ls -l target
  echo "== nothing changed"; B
  for c in rupd agents contracts; do echo "== $c changed"; echo "// x" >>crates/$c/src/lib.rs; B; du -sh $R/shadow; done
fi
