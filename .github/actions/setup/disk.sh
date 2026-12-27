#!/usr/bin/env bash
set -u

case "${1:-}" in
  free)
    if [ "$(df --output=avail -BG / | tail -n 1 | tr -dc 0-9)" -ge 40 ]; then df -h /; exit 0; fi
    sudo rm -rf /usr/local/lib/android /usr/share/dotnet /opt/ghc /usr/local/.ghcup /opt/hostedtoolcache/CodeQL \
      /usr/local/share/boost /usr/share/swift /usr/lib/jvm /usr/local/julia* /usr/local/share/powershell /opt/microsoft \
      /opt/az /usr/lib/google-cloud-sdk
    df -h / ;;
  report)
    echo "::group::disk $2"
    df -h /
    [ "$(df --output=avail -BG / | tail -n 1 | tr -dc 0-9)" -ge 20 ] || du -sh "$HOME/.cargo" "$HOME/.rustup" "$HOME/.agent-browser" "$HOME/.local/share/pnpm" "$HOME/.cache" "$HOME/.npm" \
      "${GITHUB_WORKSPACE:-.}/target" "${GITHUB_WORKSPACE:-.}/node_modules" "${GITHUB_WORKSPACE:-.}/artifacts" \
      "${RUNNER_TEMP:-/tmp}" /tmp/chrome-page-* /tmp/vite-cache-* /tmp/roundup-real-* 2>/dev/null | sort -rh | head -15
    echo "::endgroup::" ;;
esac
exit 0
