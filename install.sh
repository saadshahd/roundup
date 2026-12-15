#!/bin/sh
# Installs or updates roundup Stable and the herdr-core it needs on macOS (Apple Silicon).
#   curl -fsSL https://roundup.sh/install | sh
# ROUNDUP_DIR     install folder (default: /Applications)
# ROUNDUP_NO_OPEN set to 1 to skip opening the App
# ROUNDUP_FEED, ROUNDUP_API, ROUNDUP_CORE_FEED, ROUNDUP_CORE_DIR: other https sources and folder (tests)
set -eu

feed="${ROUNDUP_FEED:-https://github.com/saadshahd/roundup/releases/download/alpha/latest.json}"
api="${ROUNDUP_API:-https://api.github.com/repos/saadshahd/roundup/releases/tags}"
core_feed="${ROUNDUP_CORE_FEED:-https://releases.herdr.dev/core/latest.json}"
core_dir="${ROUNDUP_CORE_DIR:-$HOME/.local/bin}"
dir="${ROUNDUP_DIR:-/Applications}"
tmp=""
stage=""
core_stage=""
sudo_cmd=""

run() {
  if [ -n "$sudo_cmd" ]; then sudo "$@"; else "$@"; fi
}

cleanup() {
  [ -z "$tmp" ] || rm -rf "$tmp"
  [ -z "$core_stage" ] || rm -f "$core_stage"
  [ -z "$stage" ] || run rm -rf "$stage" 2>/dev/null || true
}
trap cleanup EXIT

die() {
  printf 'roundup install: %s.\n' "$1" >&2
  exit 1
}

# One https download into $2.
fetch() {
  case "$1" in
    https://*) ;;
    *) die "refusing the non-https address $1" ;;
  esac
  curl -fL "$1" -o "$2" 2>/dev/null || die "downloading $1 failed"
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1
  else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

verify() {
  [ -n "$2" ] || die "no SHA-256 is published for $3"
  [ "$(sha256 "$1")" = "$2" ] || die "the SHA-256 of $3 does not match the release"
}

# JSON on one line, read with sed (no jq on a clean Mac).
flat() { tr -d '\n\r\t ' <"$1"; }

[ "$(uname -s)" = "Darwin" ] && [ "$(uname -m)" = "arm64" ] ||
  die "roundup needs macOS on Apple Silicon"

tmp="$(mktemp -d)" || die "no temporary folder"

fetch "$feed" "$tmp/latest.json"
entry="$(flat "$tmp/latest.json" | sed -n 's/.*"darwin-aarch64":{\([^}]*\)}.*/\1/p')"
url="$(printf '%s' "$entry" | sed -n 's/.*"url":"\([^"]*\)".*/\1/p')"
[ -n "$url" ] || die "latest.json names no darwin-aarch64 download"
feed_sha="$(printf '%s' "$entry" | sed -n 's/.*"sha256":"\([0-9a-f]*\)".*/\1/p')"
[ -n "$feed_sha" ] || die "latest.json publishes no SHA-256 for the bundle"
case "$url" in
  https://*) ;;
  *) die "latest.json names the non-https address $url" ;;
esac

# The digest GitHub reports for the bundle's asset, from the release the URL names.
tag="$(printf '%s' "$url" | sed -n 's#^https://[^/]*/[^/]*/[^/]*/releases/download/\([^/]*\)/.*#\1#p')"
asset="$(basename "$url")"
[ -n "$tag" ] || die "latest.json names a download outside a GitHub release"
# The release API rate-limits shared addresses; a GITHUB_TOKEN, when set, goes to this one call only.
if [ -n "${GITHUB_TOKEN:-}" ]; then
  printf 'header = "Authorization: Bearer %s"\n' "$GITHUB_TOKEN" >"$tmp/curl.conf"
  curl -fL -K "$tmp/curl.conf" "$api/$tag" -o "$tmp/release.json" 2>/dev/null || die "downloading $api/$tag failed"
else
  fetch "$api/$tag" "$tmp/release.json"
fi
bundle_sha="$(flat "$tmp/release.json" | sed 's#"url":"https://api.github.com/[^"]*/releases/assets/#\
&#g' | grep "\"name\":\"$asset\"" | sed -n 's/.*"digest":"sha256:\([0-9a-f]*\)".*/\1/p' | head -n 1)"

fetch "$core_feed" "$tmp/core.json"
core_flat="$(flat "$tmp/core.json")"
core_entry="$(printf '%s' "$core_flat" | sed -n 's/.*"macos-aarch64":{\([^}]*\)}.*/\1/p')"
core_url="$(printf '%s' "$core_entry" | sed -n 's/.*"url":"\([^"]*\)".*/\1/p')"
core_sha="$(printf '%s' "$core_entry" | sed -n 's/.*"sha256":"\([^"]*\)".*/\1/p')"
[ -n "$core_url" ] || die "the herdr-core feed names no macOS Apple Silicon download"

printf 'Downloading roundup...\n'
fetch "$url" "$tmp/roundup.tar.gz"
file_sha="$(sha256 "$tmp/roundup.tar.gz")"
[ "$file_sha" = "$feed_sha" ] || die "the SHA-256 of $asset does not match the feed pin"
[ "$file_sha" = "$bundle_sha" ] || die "the SHA-256 of $asset does not match the release"
printf 'Downloading herdr-core...\n'
fetch "$core_url" "$tmp/core.tar.gz"
verify "$tmp/core.tar.gz" "$core_sha" "$(basename "$core_url")"

mkdir "$tmp/out" "$tmp/core" || die "no temporary folder"
tar -xzf "$tmp/roundup.tar.gz" -C "$tmp/out" 2>/dev/null || die "unpacking the roundup download failed"
tar -xzf "$tmp/core.tar.gz" -C "$tmp/core" 2>/dev/null || die "unpacking the herdr-core download failed"

set -- "$tmp"/out/*.app
[ "$#" -eq 1 ] && [ -d "$1" ] || die "the download holds no single .app bundle"
src="$1"
app="$(basename "$src")"
[ -f "$tmp/core/herdr-core" ] || die "the herdr-core download holds no herdr-core"

if command -v xattr >/dev/null 2>&1; then
  xattr -dr com.apple.quarantine "$src" "$tmp/core/herdr-core" 2>/dev/null || true
fi

core_stage="$core_dir/.herdr-core.new"
mkdir -p "$core_dir" 2>/dev/null || die "creating $core_dir failed"
cp "$tmp/core/herdr-core" "$core_stage" && chmod 755 "$core_stage" ||
  die "staging herdr-core in $core_dir failed"

if ! { mkdir -p "$dir" 2>/dev/null && [ -w "$dir" ]; }; then
  printf '%s needs an administrator password to install roundup.\n' "$dir"
  sudo_cmd=sudo
  run mkdir -p "$dir" || die "creating $dir failed"
fi

stage="$dir/.roundup-install.app"
old="$dir/.roundup-previous.app"
run rm -rf "$stage" "$old" || die "clearing $dir failed"
run cp -R "$src" "$stage" || die "copying the roundup bundle into $dir failed"
if [ -e "$dir/$app" ]; then
  run mv "$dir/$app" "$old" || die "replacing $dir/$app failed"
fi
if ! run mv "$stage" "$dir/$app"; then
  [ ! -e "$old" ] || run mv "$old" "$dir/$app" || true
  die "copying the roundup bundle into $dir failed"
fi
[ -z "$sudo_cmd" ] || run chown -R "$(id -un)" "$dir/$app" 2>/dev/null || true
stage=""
run rm -rf "$old" 2>/dev/null || true

mv -f "$core_stage" "$core_dir/herdr-core" || die "installing herdr-core into $core_dir failed"
core_stage=""

version="$(plutil -extract CFBundleShortVersionString raw -o - "$dir/$app/Contents/Info.plist" 2>/dev/null || true)"
printf 'Installed roundup %s at %s/%s\n' "$version" "$dir" "$app"
command -v claude >/dev/null 2>&1 ||
  printf 'Claude Code is not on PATH; install it before you use roundup.\n'

[ "${ROUNDUP_NO_OPEN:-}" = "1" ] || open "$dir/$app" >/dev/null 2>&1 || true
