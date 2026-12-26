#!/usr/bin/env bash
set -eo pipefail
mkdir -p target/app-bundle-evidence
git rev-parse HEAD > target/app-bundle-evidence/commit.txt
{
  uname -a
  sw_vers
  printf 'Runner: %s %s %s\nImage: %s %s\n' "$RUNNER_OS" "$RUNNER_ARCH" "$RUNNER_NAME" "$ImageOS" "$ImageVersion"
  rustc -Vv
  cargo -V
  node --version
  pnpm --version
  xcodebuild -version
} > target/app-bundle-evidence/identity.txt 2>&1
APP_BUNDLE_BUILT=1 just app-bundle "$@" 2>&1 | tee target/app-bundle-evidence/build.log
