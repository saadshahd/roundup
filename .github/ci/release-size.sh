#!/usr/bin/env bash
set -eo pipefail
mkdir -p target/release-evidence
git rev-parse HEAD > target/release-evidence/commit.txt
rustc -Vv > target/release-evidence/toolchain.txt
uname -a > target/release-evidence/host.txt
cp Cargo.toml target/release-evidence/Cargo.toml
python3 tools/release/check.py binary "$1" | tee target/release-evidence/size.json
