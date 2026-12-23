# The one definition of "check": CI runs exactly this. Each line runs even after one fails, and the recipe fails naming every failed line (L89).
# With <base>, the tests run only where the changes since <base> reach; a Builder passes `origin/main` (L89).
[script('loop/keep-going.sh')]
check base="":
    just check-rust {{quote(base)}}
    just check-web {{quote(base)}}

[script('loop/keep-going.sh')]
check-rust base="":
    just lint-rust {{quote(base)}}
    just test-rust-since {{quote(base)}}

# The deterministic checks a Builder run's pushes failed on, run before the push and against origin/main: no browser, no test binary, no real process (L23).
[script('loop/keep-going.sh')]
ready:
    just migrations origin/main
    just lint-web origin/main
    just lint-rust origin/main
    python3 loop/app-data.py python3 loop/launch-sites.test.py LaunchSites.test_n7_launch_sites_use_owned_data

# The size, typos and ruff scans cover the whole repo, so the PR that adds a break fails its own `pre` (L5398).
lint-repo:
    just lint-artifacts
    python3 tools/path-case/guard.py
    pnpm exec ast-grep --version
    python3 packages/lint/setup.py web
    python3 packages/lint/scan.py web

[private, positional-arguments]
if-changed base paths +cmd:
    #!/usr/bin/env bash
    set -euo pipefail
    shift 2
    if [ -n "{{base}}" ]; then
        mb=$(git merge-base {{quote(base)}} HEAD 2>/dev/null || echo {{quote(base)}})
        if [ -z "$(git diff --name-only "$mb" HEAD -- {{paths}})" ] && [ -z "$(git ls-files --others --exclude-standard -- {{paths}})" ]; then
            echo "unchanged since {{base}}: skipped"
            exit 0
        fi
    fi
    exec "$@"

[private, positional-arguments]
if-rust base +cmd:
    #!/usr/bin/env bash
    set -euo pipefail
    shift
    if [ -n "{{base}}" ]; then
        crates=$(python3 loop/affected.py rust {{quote(base)}})
        if [ -z "$crates" ]; then
            echo "no Rust crate reaches the diff since {{base}}: skipped"
            exit 0
        fi
    fi
    exec "$@"

# The Rust checks that run no test binary; CI runs them in the `lint` job (L89).
[script('loop/keep-going.sh')]
lint-rust base="": lint-repo
    & just proof-lines {{quote(base)}}
    just if-changed {{quote(base)}} "apps/desktop/src/pads" just pad-save-model
    just if-changed {{quote(base)}} "tools/file-size" python3 tools/file-size/guard.test.py
    python3 tools/file-size/guard.py {{quote(base)}}
    just if-changed {{quote(base)}} "tools/path-case" python3 tools/path-case/guard.test.py
    just if-rust {{quote(base)}} cargo fmt --check
    just clippy {{quote(base)}}
    just if-rust {{quote(base)}} cargo machete crates apps/desktop/src-tauri
    just if-rust {{quote(base)}} bash -c 'python3 packages/lint/setup.py rust && python3 packages/lint/scan.py rust'
    just if-changed {{quote(base)}} "justfile loop packages/lint" python3 loop/lint-repo.test.py
    just if-changed {{quote(base)}} "loop/affected.py loop/affected.test.py .config/nextest.toml" python3 loop/affected.test.py
    just if-changed {{quote(base)}} "loop/cache-sweep.py loop/cache-sweep.test.py" python3 loop/cache-sweep.test.py
    just if-changed {{quote(base)}} "loop/carry.py loop/carry.test.py" python3 loop/carry.test.py
    just if-changed {{quote(base)}} "loop/checks.py loop/checks.test.py loop/builder.py loop/builder.test.py" python3 loop/checks.test.py
    just if-changed {{quote(base)}} "loop/leftovers.py loop/leftovers.test.py" python3 loop/leftovers.test.py
    just if-changed {{quote(base)}} "loop/retired.py loop/retired.test.py" python3 loop/retired.test.py
    just if-changed {{quote(base)}} "loop/keep-going.sh loop/ci-lint-time.test.py apps/desktop/package.json" python3 loop/ci-lint-time.test.py
    just if-changed {{quote(base)}} "loop/install.test.sh install.sh" loop/install.test.sh
    just if-changed {{quote(base)}} ".github/ci" .github/ci/early-red.test.sh
    just if-changed {{quote(base)}} "tools/question-guard" tools/question-guard/guard.test.sh
    tools/question-guard/guard.sh
    tools/nodes-sql/guard.sh
    just if-changed {{quote(base)}} "tools/agents-state" tools/agents-state/guard.test.sh
    tools/agents-state/guard.sh
    tools/wiring/guard.sh
    just if-changed {{quote(base)}} "tools/retired-words.sh tools/retired-words.test.sh" tools/retired-words.test.sh
    tools/retired-words.sh
    just if-changed {{quote(base)}} "tools/library-reuse.sh tools/library-reuse.test.sh" tools/library-reuse.test.sh
    tools/library-reuse.sh
    tools/method-policy/guard.sh
    tools/worktree-prefix.sh
    tools/typed-calls/guard.sh

# Lints every target of the workspace; CI runs it on Linux and on macOS, whose `target_os = "macos"` code Linux never compiles (L89).
# With <base>, it runs only when the diff since <base> reaches a crate (`loop/affected.py`), so a Builder's web-only diff
# builds no cold Rust before its push (L23).
clippy base="":
    just if-rust {{quote(base)}} cargo clippy --all-targets -- -D warnings

# The Rust tests; CI passes nextest a lane's profile (`ci1` to `ci5`), a thread count or the `mac` profile (L89); `-p <crate> --test <binary>` compiles only that binary (T7188).
[script('loop/keep-going.sh')]
test-rust *args:
    just build-helpers {{args}}
    cargo nextest run {{args}}
    just contracts-fresh

# T7188c: builds `rupd`, `rup` and the `terminal` test core beside the test binaries when a test the `test-rust` <args> select starts one.
[private]
build-helpers *args:
    #!/usr/bin/env bash
    set -euo pipefail
    decision=$(python3 loop/affected.py rust-helpers {{args}})
    case $decision in
        build) exec cargo build --quiet -p rupd -p rup -p terminal --features terminal/test-support ;;
        skip) echo "no selected test starts a helper binary: build skipped" ;;
    esac

# T7188a: `test-rust` on the test binaries holding the tests named for <ids> (`loop/affected.py rust-targets`), so cargo compiles only those.
test-rust-ids +ids:
    #!/usr/bin/env bash
    set -euo pipefail
    selection=$(python3 loop/affected.py rust-targets {{ids}})
    exec just test-rust $selection {{ids}}

# L89: `test-rust` on the crates whose tests the diff since <base> reaches (`loop/affected.py`), or only on their test binaries for a diff of test files (T7188b); every crate when <base> is empty.
test-rust-since base *args:
    #!/usr/bin/env bash
    set -euo pipefail
    selection=$(python3 loop/affected.py rust {{quote(base)}})
    case $selection in
        all) exec just test-rust {{args}} ;;
        '') echo "no Rust test reaches the diff since {{base}}" ;;
        *) exec just test-rust $selection --no-tests pass {{args}} ;;
    esac

# L89: a CI lane's Rust tests: the test binaries its nextest <profile> names that the diff since <base> reaches, or every
# one when <base> is empty, built under `--workspace` with the helper binaries they start (`loop/affected.py rust-lane`).
# <args> pass to nextest as given, so a filterset needs no second quoting.
[positional-arguments]
test-rust-lane profile base *args:
    #!/usr/bin/env bash
    set -euo pipefail
    shift 2
    selection=$(python3 loop/affected.py rust-lane {{quote(profile)}} {{quote(base)}})
    if [ -z "$selection" ]; then echo "no test of {{profile}} reaches the diff since {{base}}"; exit 0; fi
    exec cargo nextest run $selection --profile {{quote(profile)}} {{ if base == "" { "" } else { "--no-tests pass" } }} "$@"

# The web checks, with the tests the diff since <base> reaches; every test when <base> is empty (L89).
[script('loop/keep-going.sh')]
check-web base="":
    just lint-web {{quote(base)}}
    just test-web-since {{quote(base)}}

# T6011a: the safe fixes of `lint-web` and `lint-rust`, by Oxlint's and rustfmt's own fix modes on the whole tree; `fix.yml` runs it before any model (L82).
[script('loop/keep-going.sh')]
fix:
    pnpm exec oxlint --fix
    cargo fmt

[private]
lint-oxlint base="":
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -n "{{base}}" ]; then
        mb=$(git merge-base {{quote(base)}} HEAD 2>/dev/null || echo {{quote(base)}})
        paths=(packages/lint package.json pnpm-lock.yaml .oxlintrc.json lefthook.yml)
        if [ -z "$(git diff --name-only "$mb" HEAD -- "${paths[@]}")" ] && [ -z "$(git ls-files --others --exclude-standard -- "${paths[@]}")" ]; then
            exec env LINT_SKIP_FIXTURES=1 pnpm lint
        fi
    fi
    exec pnpm lint

# The web checks that run no test; CI runs them in the `lint-web` job (L89).
[script('loop/keep-going.sh')]
lint-web base="":
    & just packages typecheck
    loop/rules.sh scenario-ids
    loop/rules.sh principle-gates
    broken=$(find -L .claude/skills -type l); test -z "$broken" || { echo "broken skill link: $broken"; exit 1; }
    just lint-oxlint {{quote(base)}}
    pnpm lint:styles
    pnpm typecheck
    pnpm slop
    pnpm lint:cycles

# L89: the web tests the diff since <base> reaches (`loop/affected.py`), through vitest's module graph; every test when <base> is empty. CI passes vitest a shard.
test-web-since base *args:
    #!/usr/bin/env bash
    set -euo pipefail
    files=$(python3 loop/affected.py web {{quote(base)}})
    case $files in
        all) exec just packages test {{args}} ;;
        '') echo "no web test reaches the diff since {{base}}"; exec pnpm --filter "./extensions/*" --if-present test ;;
        *) pnpm --filter "./extensions/*" --if-present test; exec pnpm --filter desktop exec vitest related --run {{args}} $files ;;
    esac

# L89: rewrites the web shard durations from the vitest reports in the logs of the `web` jobs of one or more full runs of check.yml (pick them with `gh run list --branch main --workflow check.yml`), each file averaged over the runs (CI7295a).
web-durations +runs:
    #!/usr/bin/env bash
    set -euo pipefail
    for run in {{runs}}; do
        for job in $(gh run view "$run" --json jobs --jq '.jobs[] | select(.name | startswith("web ")) | .databaseId'); do
            gh api --allow-escape-sequences "repos/{owner}/{repo}/actions/jobs/$job/logs"
        done
    done | loop/web-durations.py > apps/desktop/src/testing/shardDurations.json.new
    mv apps/desktop/src/testing/shardDurations.json.new apps/desktop/src/testing/shardDurations.json

# Regenerate every contract surface from its declarations and type metadata.
contracts:
    cargo run --quiet -p contracts --features export --bin contracts -- packages/contracts/generated

contracts-test:
    python3 -m unittest discover -v -s tools/contracts

contracts-fresh:
    python3 tools/contracts/fresh.py

# Runs a script in every pnpm workspace package (apps/*, ext/*, extensions/*), passing it <args>; packages without it are skipped, no packages is a pass.
packages script *args:
    pnpm -r --if-present {{script}} {{args}}

# Serves the real App on a fake Daemon holding the named seed (U26) and prints the URL (pass another port when 5199 is taken); no Daemon, Tauri or display needed.
harness seed="tree-40" port="5199":
    @echo "http://localhost:{{port}}/harness.html?seed={{seed}}"
    pnpm --filter desktop exec vite --port {{port}} --strictPort

# Serves the real App on the running `rupd` of a Project (U144) at http://localhost:<port>/harness.html?daemon=1; start `rupd` first, with RUPD_SOCKET if it has one. Loopback only.
harness-real project port="5199":
    #!/usr/bin/env bash
    set -euo pipefail
    path=$(cd {{quote(invocation_directory())}} && realpath -- {{quote(project)}})
    echo "http://localhost:{{port}}/harness.html?daemon=1"
    ROUNDUP_REAL_PROJECT="$path" pnpm --filter desktop exec vite --host 127.0.0.1 --port {{port}} --strictPort

# Prepare debug Daemon/CLI binaries and the SDK runtime beside them (A4691a).
build-debug:
    cargo build -p rupd -p rup -p terminal
    tools/sidecar/bundle.sh target/debug/sidecar --local-node

# Opens the development App only after its imports transform; an HTML response alone can hide a Vite error.
app project:
    #!/usr/bin/env bash
    set -euo pipefail
    path=$(cd {{quote(invocation_directory())}} && realpath -- {{quote(project)}})
    # Anything already answering on the port would answer the wait below in place of our Vite and the window would open on the wrong webview.
    if [ -n "${ROUNDUP_DEV_PORT:-}" ]; then
        port=$ROUNDUP_DEV_PORT
        ! curl --max-time 1 -sf -o /dev/null "http://localhost:$port" || { echo "something already answers on :$port; stop it first" >&2; exit 1; }
    else
        # S13: a second checkout takes the next port above the first's.
        port=5173
        while curl --max-time 1 -sf -o /dev/null "http://localhost:$port"; do
            port=$((port + 1))
            (( port <= 5272 )) || { echo "no free dev port in 5173-5272" >&2; exit 1; }
        done
    fi
    export ROUNDUP_DEV_PORT=$port
    CI=true pnpm install --frozen-lockfile
    just build-debug
    set -m
    pnpm --filter "./apps/*" --if-present dev &
    dev=$!
    set +m
    trap 'kill -- -"$dev" 2>/dev/null || true' EXIT
    # The window loads devUrl once and does not retry, so it must not open before Vite answers.
    deadline=$((SECONDS + 30))
    while (( SECONDS < deadline )); do
        kill -0 "$dev" 2>/dev/null || { echo "dev server exited before answering on :$port" >&2; exit 1; }
        curl --max-time 1 -sf -o /dev/null http://localhost:$port && break
        sleep 0.2
    done
    (( SECONDS < deadline )) || { echo "dev server did not answer on :$port within 30 s" >&2; exit 1; }
    curl --max-time 30 --fail-with-body -sS http://localhost:$port/__roundup_ready || { echo "webview imports are not ready; App was not opened" >&2; exit 1; }
    cargo build -p desktop
    echo "roundup: starting the App"
    cargo run -p desktop -- "$path"

# Builds the webview files, then rupd, rup and the App (custom-protocol, serving apps/desktop/dist) in release mode, and runs the App on them with no dev server. No bundling or signing.
app-release project:
    #!/usr/bin/env bash
    set -euo pipefail
    path=$(cd {{quote(invocation_directory())}} && realpath -- {{quote(project)}})
    pnpm -r --if-present build
    cargo build --release -p rupd -p rup -p terminal
    tools/sidecar/bundle.sh target/release/sidecar
    cargo build --release -p desktop --features custom-protocol
    cargo run --release -p desktop --features custom-protocol -- "$path"

# CI: the web dist that `tauri::generate_context!` embeds whole, minus the build reports only the budgets read, so every cargo build of `desktop` finds it.
app-bundle-web:
    CI=true pnpm install --frozen-lockfile
    pnpm -r --if-present build
    rm -r apps/desktop/dist/.vite

# CI: the one cargo build of everything the App bundle compiles, run by C9b, `app-bundle` and tauri's runner: a different `-p` list changes cargo feature unification, so every dependency rebuilds.
app-bundle-cargo targets="--bins":
    #!/usr/bin/env bash
    set -euo pipefail
    triple=$(rustc -vV | sed -n 's/^host: //p')
    # tauri exports its default minimumSystemVersion to cargo; a build without it recompiles every crate with a C build script.
    export MACOSX_DEPLOYMENT_TARGET=10.13
    if [ -z "${GHOSTTY_VT_LIB_DIR:-}" ]; then
        while IFS='=' read -r k v; do
            case "$k" in
                GHOSTTY_VT_LIB_DIR|GHOSTTY_VT_INCLUDE_DIR) export "$k=$v" ;;
            esac
        done < <(tools/ghostty-vt/ci-stage.sh)
    fi
    cargo build --locked --release --target "$triple" -p rupd -p rup -p terminal -p desktop {{targets}} --features desktop/custom-protocol,tauri/custom-protocol,desktop/gpu-terminal

# CI: the web dist and the sidecars; C9b runs this and `app-bundle` reuses it. tauri's runner links the App per channel, so linking it here too only slows rupd (run 50366872110).
app-bundle-binaries: app-bundle-web (app-bundle-cargo "--bin rupd --bin rup")

# S1/A12a: assemble a host-architecture macOS App with Tauri. Ordinary Cargo builds use no bundle inputs.
# CH7077f: `just app-bundle stable <n>` builds Stable 0.1.0-alpha.<n>, `just app-bundle dev <n>` Dev 0.1.0-dev.<n>; with TAURI_SIGNING_PRIVATE_KEY set it also signs the update archive, and APP_BUNDLE_UPDATER=1 writes an unsigned update archive.
app-bundle channel="source" n="":
    #!/usr/bin/env bash
    set -euo pipefail
    overlay=()
    case {{quote(channel)}} in
        source) overlay=(--config tauri.source.conf.json) ;;
        stable) overlay=(--config tauri.stable.conf.json --config '{"version":"0.1.0-alpha.{{n}}"}') ;;
        dev) overlay=(--config tauri.dev.conf.json --config '{"version":"0.1.0-dev.{{n}}"}') ;;
        *) echo "channel is source, stable or dev, not {{channel}}" >&2; exit 2 ;;
    esac
    if [ {{quote(channel)}} != source ] && ! [[ {{quote(n)}} =~ ^[1-9][0-9]*$ ]]; then
        echo "{{channel}} needs its build number, a positive integer" >&2; exit 2
    fi
    if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ] || [ -n "${APP_BUNDLE_UPDATER:-}" ]; then
        overlay+=(--config '{"bundle":{"createUpdaterArtifacts":true}}')
    fi
    [ "$(uname -s)" = Darwin ] || { echo "app-bundle requires macOS" >&2; exit 2; }
    triple=$(rustc -vV | sed -n 's/^host: //p')
    [ -n "${APP_BUNDLE_BUILT:-}" ] || just app-bundle-binaries
    if [ -z "${GHOSTTY_VT_LIB_DIR:-}" ]; then
        while IFS='=' read -r k v; do
            case "$k" in
                GHOSTTY_VT_LIB_DIR|GHOSTTY_VT_INCLUDE_DIR) export "$k=$v" ;;
            esac
        done < <(tools/ghostty-vt/ci-stage.sh)
    fi
    mkdir -p target/app-bundle-inputs
    for bin in rupd rup; do
        cp "target/$triple/release/$bin" "target/app-bundle-inputs/$bin-$triple"
    done
    cp -L "$GHOSTTY_VT_LIB_DIR/libghostty-vt.1.dylib" "target/app-bundle-inputs/libghostty-vt.1.dylib"
    strip -x target/app-bundle-inputs/libghostty-vt.1.dylib
    codesign --force --sign - target/app-bundle-inputs/libghostty-vt.1.dylib
    # SH12: Tailscale publishes no macOS binary, so the pinned tag is built here. The macOS
    # runner image puts no Go on PATH: CI takes Homebrew's. The tag list is the one Tailcat's own releases use.
    if [ -z "${APP_BUNDLE_BUILT:-}" ] || [ ! -x "target/app-bundle-inputs/tailcat-$triple" ]; then
        if ! command -v go >/dev/null; then
            [ -n "${CI:-}" ] || { echo "app-bundle builds Tailcat with Go: brew install go" >&2; exit 2; }
            brew install --quiet go
        fi
        tailcat=github.com/tailscale/tailcat
        tags=$(cat "$(go mod download -json "$tailcat@v0.8.0" | jq -r .Dir)/build-tags.txt")
        GOBIN="$PWD/target/tailcat-build" go install -trimpath -tags "$tags" -ldflags "-s -w" "$tailcat/cmd/tailcat@v0.8.0"
        cp target/tailcat-build/tailcat "target/app-bundle-inputs/tailcat-$triple"
    fi
    if [ -z "${APP_BUNDLE_BUILT:-}" ] || [ ! -x target/app-bundle-inputs/sidecar/node ]; then
        tools/sidecar/bundle.sh target/app-bundle-inputs/sidecar
    fi
    # HU29: each built module has its dependencies inlined by esbuild, so these files are all it needs.
    rm -rf target/app-bundle-inputs/extensions
    mkdir -p target/app-bundle-inputs/extensions/hum target/app-bundle-inputs/extensions/really target/app-bundle-inputs/extensions/jira
    cp -R extensions/hum/dist extensions/hum/defaults extensions/hum/rup-extension.json extensions/hum/package.json target/app-bundle-inputs/extensions/hum/
    cp -R extensions/really/dist extensions/really/rup-extension.json extensions/really/package.json target/app-bundle-inputs/extensions/really/
    cp -R extensions/jira/dist extensions/jira/rup-extension.json extensions/jira/package.json target/app-bundle-inputs/extensions/jira/
    printf '[]\n' > target/app-bundle-inputs/extensions/index.json
    cd apps/desktop/src-tauri
    npm exec --yes --package=@tauri-apps/cli@2.12.4 -- tauri build --ci --target "$triple" --features custom-protocol,gpu-terminal --bundles app --no-sign --runner ../../../tools/sidecar/cargo-runner.sh --config tauri.bundle.conf.json ${overlay[@]+"${overlay[@]}"}
    if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ] || [ -n "${APP_BUNDLE_UPDATER:-}" ]; then
        if ! command -v libdeflate-gzip >/dev/null; then
            [ -n "${CI:-}" ] || { echo "app-bundle packs the update with libdeflate: brew install libdeflate" >&2; exit 2; }
            brew install --quiet libdeflate
        fi
        for archive in ../../../target/"$triple"/release/bundle/macos/*.app.tar.gz; do
            gunzip "$archive"
            libdeflate-gzip -12 "${archive%.gz}"
        done
    fi
    # `--no-sign` skips the update archive's signature too, so the archive is signed on its own. It is signed after libdeflate repacks it; the updater reads only gzip.
    if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
        for archive in ../../../target/"$triple"/release/bundle/macos/*.app.tar.gz; do
            npm exec --yes --package=@tauri-apps/cli@2.12.4 -- tauri signer sign "$archive"
        done
    fi

# DF7078d-f: ship the Stable bundle built with Dev build <dev version> (`0.1.0-dev.<n>`) to the alpha feed, with the owner's gh and no rebuild.
promote dev_version:
    python3 tools/release/promote.py {{quote(dev_version)}}

promote-latest *args:
    python3 tools/release/promote.py --latest --soak {{args}}

# CB8787h: read the CPU time of the App and every rupd for 30 min; exit 1 above the Bar, 2 when a process vanished. `--build` allows the 5% of a `cargo build`.
soak *args:
    python3 tools/release/soak.py {{args}}

# Observe an already-built App after extraction, including the existing recovery and shutdown proofs.
[positional-arguments]
app-bundle-check bundle:
    #!/usr/bin/env python3
    import json
    import os
    from pathlib import Path
    import shutil
    import subprocess
    import sys
    import tempfile
    
    source = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="roundup-bundle-") as folder:
        extracted = Path(folder).resolve() / source.name
        shutil.copytree(source, extracted, symlinks=True)
        binaries = extracted / "Contents/MacOS"
        for name in ["roundup", "rupd", "rup", "tailcat", "sidecar/node"]:
            binary = binaries / name
            if (not binary.is_file() or not os.access(binary, os.X_OK)
                    or not binary.resolve().is_relative_to(extracted)):
                raise SystemExit(f"missing executable: {binary}")
        dylib = extracted / "Contents/Frameworks/libghostty-vt.1.dylib"
        if not dylib.is_file() or dylib.is_symlink() or not dylib.resolve().is_relative_to(extracted):
            raise SystemExit(f"missing or symlinked dylib: {dylib}")
        if sys.platform == "darwin":
            rpaths = subprocess.check_output(["otool", "-l", str(binaries / "roundup")], text=True)
            if "@executable_path/../Frameworks" not in rpaths:
                raise SystemExit("roundup missing @executable_path/../Frameworks rpath")
            roundup_deps = subprocess.check_output(["otool", "-L", str(binaries / "roundup")], text=True)
            if "@rpath/libghostty-vt.1.dylib" not in roundup_deps:
                raise SystemExit("roundup does not link @rpath/libghostty-vt.1.dylib")
            rupd_deps = subprocess.check_output(["otool", "-L", str(binaries / "rupd")], text=True)
            if "libghostty-vt" in rupd_deps:
                raise SystemExit("rupd unexpectedly links libghostty-vt (GT9)")
            print(json.dumps({"ghostty_vt_dylib": str(dylib), "rpath": "@executable_path/../Frameworks", "rupd_unlinked": True}), flush=True)
        tailcat = subprocess.check_output([binaries / "tailcat", "version"], text=True).strip()
        if tailcat != "v0.8.0":
            raise SystemExit(f"unexpected Tailcat: {tailcat}")
        sidecar = binaries / "sidecar"
        for path in sidecar.rglob("*"):
            if path.is_symlink() and not path.resolve().is_relative_to(extracted):
                raise SystemExit(f"sidecar depends on an external file: {path}")
        for name in ["list.mjs", "package.json", "NOTICES.md", "NODE-LICENSE",
                     "node_modules/@anthropic-ai/claude-agent-sdk/LICENSE.md"]:
            if not (sidecar / name).is_file():
                raise SystemExit(f"missing sidecar file: {name}")
        version = subprocess.check_output([sidecar / "node", "--version"], text=True).strip()
        if version != "v22.23.3":
            raise SystemExit(f"unexpected Node runtime: {version}")
        print(f"pinned Node: {version}", flush=True)
        # Import from the extracted module tree with the bundled runtime, not the checkout.
        subprocess.run([sidecar / "node", "--input-type=module", "-e",
                        "import {listSessions} from '@anthropic-ai/claude-agent-sdk';"
                        "if(typeof listSessions !== 'function') process.exit(1)"],
                       cwd=sidecar, check=True)
        print(json.dumps({"executables": str(binaries), "sidecar": "SDK import passed"}), flush=True)
        # HU29, XM2, XM13: each Extension comes built in its own folder and loads with the bundled node.
        shipped = {"hum": ["defaults/hum.json"], "jira": [], "really": []}
        for ext, extra in shipped.items():
            folder = binaries / "extensions" / ext
            for name in ["rup-extension.json", "package.json", "dist/index.js", *extra]:
                if not (folder / name).is_file():
                    raise SystemExit(f"missing {ext} file: {folder / name}")
            for path in folder.rglob("*"):
                if path.is_symlink() and not path.resolve().is_relative_to(extracted):
                    raise SystemExit(f"{ext} depends on an external file: {path}")
            subprocess.run([sidecar / "node", "--input-type=module", "-e",
                            "const m = await import(process.argv[1]);"
                            "if (typeof m.register !== 'function') process.exit(1)",
                            str(folder / "dist/index.js")], check=True)
            print(json.dumps({ext: "loads with the bundled node"}), flush=True)
        listed = json.loads((binaries / "extensions/index.json").read_text())
        if not isinstance(listed, list) or any(row["name"] in shipped or row["source"] == "bundled" for row in listed):
            raise SystemExit(f"index.json lists a bundled Extension: {listed}")
        print(json.dumps({"really": "loads with the bundled node", "index": listed}), flush=True)
        environment = os.environ.copy()
        for name in ["ROUNDUP_RUPD_BIN", "ROUNDUP_RUP_BIN", "ROUNDUP_SIDECAR_DIR"]:
            environment.pop(name, None)
        environment["ROUNDUP_TEST_APP_BIN"] = str(binaries)
        # The App ships no herdr-core (ADR 0012: the machine has one) and this runner has none, so the
        # test-support core stands in for it as `herdr-core`, as the fake `claude` stands in for the vendor.
        built = subprocess.run([
            "cargo", "build", "-p", "terminal", "--features", "test-support",
            "--bin", "herdr-core-test", "--message-format=json-render-diagnostics",
        ], stdout=subprocess.PIPE, text=True, check=True).stdout
        core = next(artifact["executable"] for artifact in map(json.loads, built.splitlines())
                    if artifact.get("reason") == "compiler-artifact"
                    and artifact["target"]["name"] == "herdr-core-test" and artifact["executable"])
        stand_in = Path(folder).resolve() / "core"
        stand_in.mkdir()
        (stand_in / "herdr-core").symlink_to(core)
        environment["PATH"] = f"{stand_in}{os.pathsep}{environment['PATH']}"
        subprocess.run([
            "cargo", "nextest", "run", "-p", "rup", "--test", "reopen", "-E", "binary(reopen)",
        ], env=environment, check=True)

# S12: renders the App's 1024 px Dock icon from the approved artwork; needs macOS's sips.
icon:
    sips -z 1024 1024 apps/desktop/src-tauri/icons/artwork.png --out apps/desktop/src-tauri/icons/icon.png >/dev/null

# Rule 7 as a command: measures a fresh Daemon (median of 11 runs), writes target/perf.json, fails on a miss against crates/perf/budgets.json.
perf *args:
    cargo build --release -p rupd -p rup -p perf
    tools/sidecar/bundle.sh target/release/sidecar
    ./target/release/perf {{args}}

# Keystroke-to-render p95 in the real App's WKWebView (macOS only; scenarios/perf.md K1-K3, R11). Builds the App with the probe into target/perf-app and opens its window, kept above every other window and Space, for about 40 s per run, and refuses unless ROUNDUP_ALLOW_WINDOW=1.
perf-keystroke *args:
    #!/usr/bin/env bash
    set -euo pipefail
    [ "${ROUNDUP_ALLOW_WINDOW:-}" = 1 ] || { echo "perf-keystroke opens a window over your screen for about 40 s per run and types into it; set ROUNDUP_ALLOW_WINDOW=1 only when the user asked for the run" >&2; exit 2; }
    dist={{quote(justfile_directory())}}/target/perf-dist
    workload=idle
    for arg in {{args}}; do [ "$arg" != --flood ] || workload=flood; done
    VITE_ROUNDUP_PERF=1 VITE_ROUNDUP_PERF_WORKLOAD="$([ "$workload" = flood ] && echo flood || true)" pnpm --filter desktop exec vite build --outDir "$dist" --emptyOutDir
    TAURI_CONFIG=$(jq -nc --arg dist "$dist" '{build: {frontendDist: $dist}, app: {windows: [{title: "roundup", alwaysOnTop: true, visibleOnAllWorkspaces: true}]}}') \
        cargo build --release -p rupd -p rup -p desktop --features desktop/custom-protocol --target-dir target/perf-app
    cargo build --release -p perf
    ./target/release/perf-keystroke {{args}}

perf-keystroke-gpu *args:
    #!/usr/bin/env bash
    set -euo pipefail
    [ "${ROUNDUP_ALLOW_WINDOW:-}" = 1 ] || { echo "perf-keystroke-gpu opens a window over your screen for about 40 s per run and types into it; set ROUNDUP_ALLOW_WINDOW=1 only when the user asked for the run" >&2; exit 2; }
    dist={{quote(justfile_directory())}}/target/perf-dist-gpu
    workload=idle
    for arg in {{args}}; do [ "$arg" != --flood ] || workload=flood; done
    VITE_ROUNDUP_PERF=1 VITE_ROUNDUP_PERF_GPU=1 VITE_ROUNDUP_GPU_TERMINAL=1 VITE_ROUNDUP_PERF_WORKLOAD="$([ "$workload" = flood ] && echo flood || true)" pnpm --filter desktop exec vite build --outDir "$dist" --emptyOutDir
    TAURI_CONFIG=$(jq -nc --arg dist "$dist" '{build: {frontendDist: $dist}, app: {windows: [{title: "roundup", alwaysOnTop: true, visibleOnAllWorkspaces: true}]}}') \
        cargo build --release -p rupd -p rup -p desktop --features desktop/custom-protocol --target-dir target/perf-app-gpu
    cargo build --release -p perf
    ./target/release/perf-keystroke --app target/perf-app-gpu/release/roundup {{args}}

# The web view's memory after 10 Agents and 10 Terminals were opened once (macOS only; scenarios/terminal-emulator-release.md U8892e): runs `footprint <pid>` of the WebKit content process, saves it for `just perf --webview-footprint` and prints `footprint <pid>: <MB> MB`. Exits 1 above 400 MB and 2 for fewer than 10 of either or no content process. Starts no App.
perf-footprint *args:
    cargo build --release -p perf --bin perf-footprint
    ./target/release/perf-footprint {{args}}

# The frame-interval run of one `docs/motion.md` workload (glyphs, layers or todos) in the real App's WKWebView (macOS only; scenarios/ui-motion.md U3010e, runbook docs/motion-native-runbook.md). Builds the App with the recorder into target/perf-app and opens its window, kept above every other window and Space, for about 100 s, and refuses unless ROUNDUP_ALLOW_WINDOW=1.
perf-frames workload *args:
    #!/usr/bin/env bash
    set -euo pipefail
    [ "${ROUNDUP_ALLOW_WINDOW:-}" = 1 ] || { echo "perf-frames opens a window over your screen for about 100 s and drives it; set ROUNDUP_ALLOW_WINDOW=1 only when the user asked for the run" >&2; exit 2; }
    dist={{quote(justfile_directory())}}/target/perf-dist
    VITE_ROUNDUP_PERF=1 VITE_ROUNDUP_PERF_WORKLOAD={{quote(workload)}} pnpm --filter desktop exec vite build --outDir "$dist" --emptyOutDir
    TAURI_CONFIG=$(jq -nc --arg dist "$dist" '{build: {frontendDist: $dist}, app: {windows: [{title: "roundup", alwaysOnTop: true, visibleOnAllWorkspaces: true}]}}') \
        cargo build --release -p rupd -p rup -p desktop --features desktop/custom-protocol --target-dir target/perf-app
    cargo build --release -p perf
    ./target/release/perf-keystroke --frames --out target/perf-frames-{{workload}}.json {{args}}

# P7547c: everystate on the Pad save model; fails on a rule violation or a stale padSave.dump.
pad-save-model:
    python3 apps/desktop/src/pads/padSave.model.py --check

# V1: checksum-checked Bend and Lean v4.34.0 via elan; verify both versions on every setup.
proofs-setup:
    proofs/setup.sh

# V2: ordinary proof, Lean-checked --verdict, and eight mutation refusals. `just check` runs it.
proofs: proofs-setup
    proofs/check.sh

proofs-test: proofs-setup
    proofs/proofs.test.sh

[private]
[script('loop/keep-going.sh')]
proof-lines base="":
    just if-changed {{quote(base)}} "proofs justfile" just proofs
    just if-changed {{quote(base)}} "proofs/setup.sh proofs/check.sh proofs/proofs.test.sh proofs/messages/mutants/run.sh" just proofs-test

# L105: the web tests with the captures of the named ids (comma-separated, as on the PR's `Scenarios:` line) written to artifacts/ux/<id>/ (images and videos stay untracked: attach them to the PR with `gh pr edit --attach`); `just check` writes none.
capture ids:
    ROUNDUP_CAPTURES={{quote(ids)}} just packages test

# R24: six release idle phases in WKWebView; never run this opt-in from Linux/CI.
perf-idle *args:
    #!/usr/bin/env bash
    set -euo pipefail
    [ "${ROUNDUP_ALLOW_WINDOW:-}" = 1 ] || { echo "perf-idle opens a native window and requires focus/hide interaction for six phases; set ROUNDUP_ALLOW_WINDOW=1 only for an authorized Mac round" >&2; exit 2; }
    [ "$(uname -s)" = Darwin ] || { echo "perf-idle unsupported host: $(uname -s); macos required" >&2; exit 2; }
    rg -q '^\[profile.release\]' Cargo.toml || { echo "perf-idle: release-profile implementation #3807 must land before native calibration (#3777 delivered its specification)" >&2; exit 2; }
    mkdir -p target
    build_log=$(mktemp -d target/perf-idle-build.XXXXXX)
    set +e
    (
        set -ex
        dist={{quote(justfile_directory())}}/target/perf-idle-dist
        VITE_ROUNDUP_IDLE_PERF=1 pnpm --filter desktop exec vite build --outDir "$dist" --emptyOutDir
        TAURI_CONFIG=$(jq -nc --arg dist "$dist" '{build: {frontendDist: $dist}}') \
            cargo build --release -p rupd -p rup -p desktop --features desktop/custom-protocol,desktop/idle-perf --target-dir target/perf-idle-app
        cargo build --release -p perf --bin perf-idle
    ) > >(tee "$build_log/stdout") 2> >(tee "$build_log/stderr" >&2)
    build_status=$?
    set -e
    if [ "$build_status" -ne 0 ]; then
        jq -n --argjson status "$build_status" --arg raw "$build_log" '{exit: 2, build_status: $status, raw: $raw, native_validation: "not measured", memory_status: "provisional", phases: ["10 focused", "10 unfocused", "10 hidden", "1 focused", "1 unfocused", "1 hidden"], error: "release build failed; command and output retained"}' | tee "$build_log/report.json"
        [ -e target/perf-idle.json ] || cp "$build_log/report.json" target/perf-idle.json
        exit 2
    fi
    ./target/release/perf-idle {{args}}

# B4522: filename-only Git-tree guard and fixtures; no build or dependencies.
migrations base="":
    python3 tools/migrations/guard.py {{quote(base)}}
    python3 tools/migrations/guard.test.py

# SZ5455b/d: inspect the index, including force-added output ignored by ordinary staging.
lint-artifacts:
    #!/usr/bin/env python3
    import subprocess
    import sys

    paths = subprocess.check_output(["git", "ls-files", "-z", "--", "artifacts/"]).split(b"\0")
    forbidden = [path for path in paths if path and not (path.startswith(b"artifacts/ux/") and path.endswith(b".json"))]
    for path in forbidden:
        print(f"SZ5455d: forbidden tracked run output: {path!r}; only artifacts/ux/**/*.json readings may be tracked", file=sys.stderr)
    sys.exit(bool(forbidden))
