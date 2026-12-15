#!/usr/bin/env bash
# Tests for install.sh (IS8906a to e, i) with stubbed uname, curl and sudo. Usage: loop/install.test.sh
set -uo pipefail

script="$(cd "$(dirname "$0")/.." && pwd)/install.sh"
failures=0
root=$(mktemp -d)
trap 'chmod -R u+w "$root" 2>/dev/null; rm -rf "$root"' EXIT

fail() { printf 'FAIL %s\n' "$1"; failures=$((failures + 1)); }

sha() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

# A world with a bundle (Info.plist holds a marker), a core, their feeds, and stubs on PATH.
# FAIL_ON names a URL substring the stub curl refuses; BAD_DIGEST serves a wrong bundle digest.
new_world() {
  w=$(mktemp -d -p "$root")
  mkdir -p "$w/bin" "$w/srv/Roundup.app/Contents" "$w/core" "$w/home"
  echo "version-1" >"$w/srv/Roundup.app/Contents/Info.plist"
  tar -czf "$w/bundle.tar.gz" -C "$w/srv" Roundup.app
  printf '#!/bin/sh\necho hc 0\n' >"$w/core/herdr-core"
  tar -czf "$w/core.tar.gz" -C "$w/core" herdr-core
  local url="https://github.com/o/r/releases/download/v1/roundup_aarch64.app.tar.gz" digest
  digest=$(sha "$w/bundle.tar.gz")
  [ -z "${BAD_DIGEST:-}" ] || digest=$(printf 0 | sha256sum | cut -d' ' -f1)
  printf '{"version":"1","platforms":{"darwin-aarch64":{"url":"%s","signature":"x","sha256":"%s"}}}' "${BUNDLE_URL:-$url}" "${FEED_SHA:-$digest}" >"$w/latest.json"
  printf '{"assets":[{"url":"https://api.github.com/repos/o/r/releases/assets/1","name":"roundup_aarch64.app.tar.gz","uploader":{"login":"x"},"digest":"sha256:%s"}]}' "$digest" >"$w/release.json"
  printf '{"version":"1","targets":{"macos-aarch64":{"url":"https://releases.example/core.tar.gz","sha256":"%s"}}}' "$(sha "$w/core.tar.gz")" >"$w/core.json"
  cat >"$w/bin/curl" <<'CURL'
#!/bin/sh
url="" out=""
while [ $# -gt 0 ]; do case $1 in -o) out=$2; shift ;; http*) url=$1 ;; esac; shift; done
[ -z "${FAIL_ON:-}" ] || case $url in *"$FAIL_ON"*) exit 22 ;; esac
case $url in
  */core/latest.json) cp "$W/core.json" "$out" ;;
  */latest.json) cp "$W/latest.json" "$out" ;;
  */releases/tags/*) cp "$W/release.json" "$out" ;;
  *core.tar.gz) cp "$W/core.tar.gz" "$out" ;;
  *.app.tar.gz) cp "$W/bundle.tar.gz" "$out" ;;
  *) exit 22 ;;
esac
CURL
  printf '#!/bin/sh\n[ "$1" = -s ] && echo Darwin || echo "${FAKE_ARCH:-arm64}"\n' >"$w/bin/uname"
  printf '#!/bin/sh\necho called >>"$W/sudo.log"\nchmod u+w "$ROUNDUP_DIR"\nexec "$@"\n' >"$w/bin/sudo"
  chmod +x "$w/bin/"*
}

# install <extra env...>: runs the script in the current world; stdout in $w/out, stderr in $w/err.
install() {
  env -u FAIL_ON W="$w" ROUNDUP_DIR="$w/apps" PATH="$w/bin:$PATH" HOME="$w/home" ROUNDUP_DIR="$w/apps" ROUNDUP_NO_OPEN=1 \
    ROUNDUP_FEED=https://github.com/o/r/releases/download/alpha/latest.json \
    ROUNDUP_API=https://api.github.com/repos/o/r/releases/tags \
    ROUNDUP_CORE_FEED=https://releases.example/core/latest.json \
    "$@" sh "$script" >"$w/out" 2>"$w/err"
}

new_world
install || fail "install failed: $(cat "$w/err")"
[ -f "$w/apps/Roundup.app/Contents/Info.plist" ] && [ -x "$w/home/.local/bin/herdr-core" ] ||
  fail "is8906a_installs_both"
new_world
install FAKE_ARCH=x86_64 && fail "is8906a_unsupported_host: succeeded"
[ "$(wc -l <"$w/err")" = 1 ] && [ ! -e "$w/apps" ] && [ ! -e "$w/home/.local" ] || fail "is8906a_unsupported_host"

BAD_DIGEST=1 new_world
install && fail "is8906b_digest_mismatch_installs_nothing: succeeded"
[ ! -e "$w/apps" ] && [ ! -e "$w/home/.local" ] || fail "is8906b_digest_mismatch_installs_nothing"
FEED_SHA=0000000000000000000000000000000000000000000000000000000000000000 new_world
install && fail "is8906b_feed_sha_mismatch_installs_nothing: succeeded"
[ ! -e "$w/apps" ] && [ ! -e "$w/home/.local" ] || fail "is8906b_feed_sha_mismatch_installs_nothing"
BUNDLE_URL=http://github.com/o/r/releases/download/v1/roundup_aarch64.app.tar.gz new_world
install && fail "is8906b_rejects_http_url: succeeded"
[ ! -e "$w/apps" ] && [ "$(wc -l <"$w/err")" = 1 ] || fail "is8906b_rejects_http_url"

for step in latest.json releases/tags core/latest.json app.tar.gz core.tar.gz; do
  new_world
  install FAIL_ON=$step && fail "is8906c_failure_prints_one_line ($step): succeeded"
  grep -Eq '^roundup install: .*\.$' "$w/err" && [ "$(wc -l <"$w/err")" = 1 ] || fail "is8906c_failure_prints_one_line ($step): $(cat "$w/err")"
done
new_world
mkdir -p "$w/apps/Roundup.app/Contents" "$w/tmpdir"
echo old >"$w/apps/Roundup.app/Contents/Info.plist"
install FAIL_ON=core.tar.gz TMPDIR="$w/tmpdir"
[ "$(cat "$w/apps/Roundup.app/Contents/Info.plist")" = old ] && [ -z "$(ls "$w/tmpdir")" ] ||
  fail "is8906c_failure_prints_one_line: earlier install or temporary folder"

new_world
mkdir -p "$w/home/.roundup"
echo data >"$w/home/.roundup/db"
before=$(sha "$w/home/.roundup/db")
install || fail "is8906e first run"
echo version-2 >"$w/srv/Roundup.app/Contents/Info.plist"
tar -czf "$w/bundle.tar.gz" -C "$w/srv" Roundup.app
sed -i.bak "s/sha256:[0-9a-f]*/sha256:$(sha "$w/bundle.tar.gz")/" "$w/release.json"
sed -i.bak "s/\"sha256\":\"[0-9a-f]*\"/\"sha256\":\"$(sha "$w/bundle.tar.gz")\"/" "$w/latest.json"
install || fail "is8906e second run: $(cat "$w/err")"
[ "$(cat "$w/apps/Roundup.app/Contents/Info.plist")" = version-2 ] && [ "$(sha "$w/home/.roundup/db")" = "$before" ] ||
  fail "is8906e_rerun_keeps_data"
[ ! -e "$w/sudo.log" ] || fail "is8906e_sudo_only_when_unwritable: sudo ran on a writable folder"

if [ "$(id -u)" != 0 ]; then
  new_world
  mkdir "$w/apps" && chmod 555 "$w/apps"
  install || fail "is8906e unwritable run: $(cat "$w/err")"
  chmod 755 "$w/apps"
  [ -s "$w/sudo.log" ] && grep -q 'administrator password' "$w/out" && [ -f "$w/apps/Roundup.app/Contents/Info.plist" ] ||
    fail "is8906e_sudo_only_when_unwritable"
fi

new_world
mkdir -p "$w/home/.local/bin" "$w/apps/Roundup.app/Contents"
echo old-core >"$w/home/.local/bin/herdr-core"
core_before=$(sha "$w/home/.local/bin/herdr-core")
cat >"$w/bin/cp" <<'CP'
#!/bin/sh
case "$*" in *.roundup-install.app*) exit 1 ;; esac
exec /bin/cp "$@"
CP
chmod +x "$w/bin/cp"
install && fail "is8906i_app_copy_failure_keeps_earlier_core: succeeded"
[ "$(sha "$w/home/.local/bin/herdr-core")" = "$core_before" ] && [ "$(ls -A "$w/home/.local/bin")" = herdr-core ] ||
  fail "is8906i_app_copy_failure_keeps_earlier_core"

[ "$failures" = 0 ] && echo "install.test.sh: ok"
exit "$failures"
