# Everything CI checks; with <base>, tests only what the diff since <base> reaches.
[script('loop/keep-going.sh')]
check base="":
    just check-rust {{quote(base)}}
    just check-web {{quote(base)}}

[script('loop/keep-going.sh')]
check-rust base="":
    just lint-rust {{quote(base)}}
    just test-rust-since {{quote(base)}}

# The checks to run before a push, against origin/main.
[script('loop/keep-going.sh')]
ready:
    just migrations origin/main
    just lint-web origin/main
    just lint-rust origin/main
    python3 loop/app-data.py python3 loop/launch-sites.test.py LaunchSites.test_n7_launch_sites_use_owned_data

# The size, typos and ruff scans of the whole repo.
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

# The Rust checks that run no test binary.
lint-rust base="":
    #!/usr/bin/env bash
    set -euo pipefail
    spec=$(python3 loop/affected.py spec {{quote(base)}})
    [ -z "$spec" ] || exec just lint-rust-spec {{quote(base)}} $spec
    exec just lint-rust-all {{quote(base)}}

[private]
[script('loop/keep-going.sh')]
lint-rust-spec base +paths:
    python3 tools/path-case/guard.py
    python3 tools/file-size/guard.py {{quote(base)}}
    python3 packages/lint/setup.py web
    python3 packages/lint/scan.py size --only {{paths}}
    python3 packages/lint/scan.py typos --only {{paths}}

[private]
[script('loop/keep-going.sh')]
lint-rust-all base="": lint-repo
    & just proof-lines {{quote(base)}}
    just if-changed {{quote(base)}} "apps/desktop/src/pads" just pad-save-model
    just if-changed {{quote(base)}} "tools/file-size" python3 tools/file-size/guard.test.py
    python3 tools/file-size/guard.py {{quote(base)}}
    just if-changed {{quote(base)}} "tools/path-case" python3 tools/path-case/guard.test.py
    just if-changed {{quote(base)}} "tools/order-count crates/storage/migrations" python3 tools/order-count/count_test.py
    just if-rust {{quote(base)}} cargo fmt --check
    just clippy {{quote(base)}}
    just if-rust {{quote(base)}} cargo machete crates apps/desktop/src-tauri
    just if-rust {{quote(base)}} bash -c 'python3 packages/lint/setup.py rust && python3 packages/lint/scan.py rust'
    just if-changed {{quote(base)}} "justfile loop packages/lint" python3 loop/lint-repo.test.py
    just if-changed {{quote(base)}} "loop/affected.py loop/affected.test.py loop/spec_only.py .config/nextest.toml" python3 loop/affected.test.py
    just if-changed {{quote(base)}} "loop/cache-sweep.py loop/cache-sweep.test.py" python3 loop/cache-sweep.test.py
    just if-changed {{quote(base)}} "loop/carry.py loop/carry.test.py" python3 loop/carry.test.py
    just if-changed {{quote(base)}} "loop/checks.py loop/checks.test.py loop/builder.py loop/builder.test.py" python3 loop/checks.test.py
    just if-changed {{quote(base)}} "loop/leftovers.py loop/leftovers.test.py" python3 loop/leftovers.test.py
    just if-changed {{quote(base)}} "loop/retired.py loop/retired.test.py" python3 loop/retired.test.py
    just if-changed {{quote(base)}} "loop/spec_review.py loop/spec_review.test.py loop/builder.py" python3 loop/spec_review.test.py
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

# Lints every workspace target; with <base>, only when the diff reaches a crate.
clippy base="":
    just if-rust {{quote(base)}} cargo clippy --all-targets -- -D warnings

# The Rust tests; <args> go to nextest.
[script('loop/keep-going.sh')]
test-rust *args:
    just build-helpers {{args}}
    cargo nextest run {{args}}
    just contracts-fresh-if-selected {{args}}

[private]
build-helpers *args:
    #!/usr/bin/env bash
    set -euo pipefail
    build=$(python3 loop/affected.py rust-helpers {{args}})
    case $build in
        skip) echo "no helper binary to build beside this run: build skipped" ;;
        *) exec cargo build --quiet $build ;;
    esac

[private]
contracts-fresh-if-selected *args:
    #!/usr/bin/env bash
    set -euo pipefail
    decision=$(python3 loop/affected.py rust-contracts {{args}})
    case $decision in
        fresh) exec just contracts-fresh ;;
        skip) echo "the run selects no contracts crate: generated output check skipped" ;;
    esac

# The test binaries holding the tests named for <ids>.
test-rust-ids +ids:
    #!/usr/bin/env bash
    set -euo pipefail
    selection=$(python3 loop/affected.py rust-targets {{ids}})
    exec just test-rust $selection {{ids}}

# The Rust tests the diff since <base> reaches; all when <base> is empty.
test-rust-since base *args:
    #!/usr/bin/env bash
    set -euo pipefail
    selection=$(python3 loop/affected.py rust {{quote(base)}})
    case $selection in
        all) exec just test-rust {{args}} ;;
        '') echo "no Rust test reaches the diff since {{base}}" ;;
        *) exec just test-rust $selection --no-tests pass {{args}} ;;
    esac

# A CI lane's Rust tests: nextest <profile>, the diff since <base>.
[positional-arguments]
test-rust-lane profile base *args:
    #!/usr/bin/env bash
    set -euo pipefail
    shift 2
    selection=$(python3 loop/affected.py rust-lane {{quote(profile)}} {{quote(base)}})
    if [ -z "$selection" ]; then echo "no test of {{profile}} reaches the diff since {{base}}"; exit 0; fi
    exec cargo nextest run $selection --profile {{quote(profile)}} {{ if base == "" { "" } else { "--no-tests pass" } }} "$@"

# The web checks, with the tests the diff since <base> reaches.
[script('loop/keep-going.sh')]
check-web base="":
    just lint-web {{quote(base)}}
    just test-web-since {{quote(base)}}

# The safe lint and format fixes of the whole tree.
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

# The web checks that run no test.
lint-web base="":
    #!/usr/bin/env bash
    set -euo pipefail
    spec=$(python3 loop/affected.py spec {{quote(base)}})
    [ -z "$spec" ] || exec just lint-web-spec
    exec just lint-web-all {{quote(base)}}

[private]
[script('loop/keep-going.sh')]
lint-web-spec:
    loop/rules.sh scenario-ids
    loop/rules.sh principle-gates

[private]
[script('loop/keep-going.sh')]
lint-web-all base="":
    & just packages typecheck
    loop/rules.sh scenario-ids
    loop/rules.sh principle-gates
    loop/rules.sh rupd-module-allow
    broken=$(find -L .claude/skills -type l); test -z "$broken" || { echo "broken skill link: $broken"; exit 1; }
    just lint-oxlint {{quote(base)}}
    pnpm lint:styles
    pnpm typecheck
    pnpm slop
    pnpm lint:cycles

# The web tests the diff since <base> reaches; all when <base> is empty.
test-web-since base *args:
    #!/usr/bin/env bash
    set -euo pipefail
    files=$(python3 loop/affected.py web {{quote(base)}})
    case $files in
        all) exec just packages test {{args}} ;;
        '') echo "no web test reaches the diff since {{base}}"; exec pnpm --filter "./extensions/*" --if-present test ;;
        *) pnpm --filter "./extensions/*" --if-present test; exec pnpm --filter desktop exec vitest related --run {{args}} $files ;;
    esac

# Rewrites web shard durations from the logs of full check.yml runs.
web-durations +runs:
    #!/usr/bin/env bash
    set -euo pipefail
    for run in {{runs}}; do
        for job in $(gh run view "$run" --json jobs --jq '.jobs[] | select(.name | startswith("web ")) | .databaseId'); do
            gh api --allow-escape-sequences "repos/{owner}/{repo}/actions/jobs/$job/logs"
        done
    done | loop/web-durations.py > apps/desktop/src/testing/shardDurations.json.new
    mv apps/desktop/src/testing/shardDurations.json.new apps/desktop/src/testing/shardDurations.json

# Regenerate every contract surface from its declarations.
contracts:
    cargo run --quiet -p contracts --features export --bin contracts -- packages/contracts/generated

contracts-test:
    python3 -m unittest discover -v -s tools/contracts

contracts-fresh:
    python3 tools/contracts/fresh.py

# Runs a script in every pnpm workspace package that has it.
packages script *args:
    pnpm -r --if-present {{script}} {{args}}

# The App on a fake Daemon with a named seed; prints the URL.
harness seed="tree-40" port="5199":
    @echo "http://localhost:{{port}}/harness.html?seed={{seed}}"
    pnpm --filter desktop exec vite --port {{port}} --strictPort

# The App on a Project's running rupd, at /harness.html?daemon=1.
harness-real project port="5199":
    #!/usr/bin/env bash
    set -euo pipefail
    path=$(cd {{quote(invocation_directory())}} && realpath -- {{quote(project)}})
    echo "http://localhost:{{port}}/harness.html?daemon=1"
    ROUNDUP_REAL_PROJECT="$path" pnpm --filter desktop exec vite --host 127.0.0.1 --port {{port}} --strictPort

# Debug rupd and rup with the SDK runtime beside them.
build-debug:
    cargo build -p rupd -p rup -p terminal
    tools/sidecar/bundle.sh target/debug/sidecar --local-node

# Opens the development App on <project>.
app project:
    #!/usr/bin/env bash
    set -euo pipefail
    path=$(cd {{quote(invocation_directory())}} && realpath -- {{quote(project)}})
    if [ -n "${ROUNDUP_DEV_PORT:-}" ]; then
        port=$ROUNDUP_DEV_PORT
        ! curl --max-time 1 -sf -o /dev/null "http://localhost:$port" || { echo "something already answers on :$port; stop it first" >&2; exit 1; }
    else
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

# Release build of the App with no dev server, then runs it on <project>.
app-release project:
    #!/usr/bin/env bash
    set -euo pipefail
    path=$(cd {{quote(invocation_directory())}} && realpath -- {{quote(project)}})
    pnpm -r --if-present build
    cargo build --release -p rupd -p rup -p terminal
    tools/sidecar/bundle.sh target/release/sidecar
    cargo build --release -p desktop --features custom-protocol
    cargo run --release -p desktop --features custom-protocol -- "$path"

# CI: the web dist the App embeds.
app-bundle-web:
    CI=true pnpm install --frozen-lockfile
    pnpm -r --if-present build
    rm -r apps/desktop/dist/.vite

# CI: the one cargo build of everything the App bundle compiles.
app-bundle-cargo targets="--bins":
    #!/usr/bin/env bash
    set -euo pipefail
    triple=$(rustc -vV | sed -n 's/^host: //p')
    export MACOSX_DEPLOYMENT_TARGET=10.13
    if [ -z "${GHOSTTY_VT_LIB_DIR:-}" ]; then
        while IFS='=' read -r k v; do
            case "$k" in
                GHOSTTY_VT_LIB_DIR|GHOSTTY_VT_INCLUDE_DIR) export "$k=$v" ;;
            esac
        done < <(tools/ghostty-vt/ci-stage.sh)
    fi
    cargo build --locked --release --target "$triple" -p rupd -p rup -p terminal -p desktop {{targets}} --features desktop/custom-protocol,tauri/custom-protocol,desktop/gpu-terminal

# CI: the web dist and the sidecars.
app-bundle-binaries: app-bundle-web (app-bundle-cargo "--bin rupd --bin rup")

# Assembles the macOS App: `stable <n>` or `dev <n>`.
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
    rm -rf target/app-bundle-inputs/extensions
    mkdir -p target/app-bundle-inputs/extensions/hum target/app-bundle-inputs/extensions/really target/app-bundle-inputs/extensions/jira
    cp -R extensions/hum/dist extensions/hum/defaults extensions/hum/rup-extension.json extensions/hum/package.json target/app-bundle-inputs/extensions/hum/
    cp -R extensions/really/dist extensions/really/rup-extension.json extensions/really/package.json target/app-bundle-inputs/extensions/really/
    cp -R extensions/jira/dist extensions/jira/rup-extension.json extensions/jira/package.json target/app-bundle-inputs/extensions/jira/
    printf '[]\n' > target/app-bundle-inputs/extensions/index.json
    cd apps/desktop/src-tauri
    npm exec --yes --package=@tauri-apps/cli@2.12.4 -- tauri build --ci --target "$triple" --features custom-protocol,gpu-terminal --bundles app --no-sign --runner ../../../tools/sidecar/cargo-runner.sh --config tauri.bundle.conf.json ${overlay[@]+"${overlay[@]}"}
    app=$(ls -td ../../../target/"$triple"/release/bundle/macos/*.app | head -1)
    codesign --verify --strict -R '=anchor apple generic and certificate leaf[subject.OU] = "HX7739G8FX"' "$app/Contents/MacOS/sidecar/node" || { echo "$app: sidecar/node does not carry the signature of the Node.js Foundation (EP35)" >&2; exit 1; }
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
    if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
        for archive in ../../../target/"$triple"/release/bundle/macos/*.app.tar.gz; do
            npm exec --yes --package=@tauri-apps/cli@2.12.4 -- tauri signer sign "$archive"
        done
    fi

# Ship the Stable bundle built with Dev build <dev_version>, with your gh.
promote dev_version:
    python3 tools/release/promote.py {{quote(dev_version)}}

promote-latest *args:
    python3 tools/release/promote.py --latest --soak {{args}}

# CPU of the App and rupd for 30 min against the Bar.
soak *args:
    python3 tools/release/soak.py {{args}}

# Checks an already built App after extraction.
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
        subprocess.run([sidecar / "node", "--input-type=module", "-e",
                        "import {listSessions} from '@anthropic-ai/claude-agent-sdk';"
                        "if(typeof listSessions !== 'function') process.exit(1)"],
                       cwd=sidecar, check=True)
        print(json.dumps({"executables": str(binaries), "sidecar": "SDK import passed"}), flush=True)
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

# Renders the App's Dock icon (needs macOS sips).
icon:
    sips -z 1024 1024 apps/desktop/src-tauri/icons/artwork.png --out apps/desktop/src-tauri/icons/icon.png >/dev/null

# Measures a fresh Daemon against crates/perf/budgets.json.
perf *args:
    cargo build --release -p rupd -p rup -p perf
    tools/sidecar/bundle.sh target/release/sidecar
    ./target/release/perf {{args}}

# macOS, opens a window: keystroke-to-render p95; needs ROUNDUP_ALLOW_WINDOW=1.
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
    if [ -z "${GHOSTTY_VT_LIB_DIR:-}" ]; then
        while IFS='=' read -r k v; do
            case "$k" in
                GHOSTTY_VT_LIB_DIR|GHOSTTY_VT_INCLUDE_DIR) export "$k=$v" ;;
            esac
        done < <(tools/ghostty-vt/ci-stage.sh)
    fi
    dist={{quote(justfile_directory())}}/target/perf-dist-gpu
    workload=idle
    for arg in {{args}}; do [ "$arg" != --flood ] || workload=flood; done
    VITE_ROUNDUP_PERF=1 VITE_ROUNDUP_PERF_GPU=1 VITE_ROUNDUP_GPU_TERMINAL=1 VITE_ROUNDUP_PERF_WORKLOAD="$([ "$workload" = flood ] && echo flood || true)" pnpm --filter desktop exec vite build --outDir "$dist" --emptyOutDir
    TAURI_CONFIG=$(jq -nc --arg dist "$dist" '{build: {frontendDist: $dist}, app: {windows: [{title: "roundup", alwaysOnTop: true, visibleOnAllWorkspaces: true}]}}') \
        cargo build --release -p rupd -p rup -p desktop --features desktop/custom-protocol,desktop/gpu-terminal --target-dir target/perf-app-gpu
    cargo build --release -p perf
    ./target/release/perf-keystroke --app target/perf-app-gpu/release/roundup {{args}}

# macOS: web view memory against 400 MB; starts no App.
perf-footprint *args:
    cargo build --release -p perf --bin perf-footprint
    ./target/release/perf-footprint {{args}}

# macOS, opens a window: frame intervals of a docs/motion.md workload.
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

# Model-checks the Pad save flow with everystate.
pad-save-model:
    python3 apps/desktop/src/pads/padSave.model.py --check

# Installs the pinned Bend and Lean.
proofs-setup:
    proofs/setup.sh

# Checks the proofs and their mutants.
proofs: proofs-setup
    proofs/check.sh

proofs-test: proofs-setup
    proofs/proofs.test.sh

[private]
[script('loop/keep-going.sh')]
proof-lines base="":
    just if-changed {{quote(base)}} "proofs justfile" just proofs
    just if-changed {{quote(base)}} "proofs/setup.sh proofs/check.sh proofs/proofs.test.sh proofs/messages/mutants/run.sh" just proofs-test

# Web tests that write captures of <ids> to artifacts/ux/.
capture ids:
    ROUNDUP_CAPTURES={{quote(ids)}} just packages test

# macOS only, never in CI: release idle phases in WKWebView.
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

# Guards migration numbering against <base>.
migrations base="":
    python3 tools/migrations/guard.py {{quote(base)}}
    python3 tools/migrations/guard.test.py

# Fails on build output tracked by git.
lint-artifacts:
    #!/usr/bin/env python3
    import subprocess
    import sys

    paths = subprocess.check_output(["git", "ls-files", "-z", "--", "artifacts/"]).split(b"\0")
    forbidden = [path for path in paths if path and not (path.startswith(b"artifacts/ux/") and path.endswith(b".json"))]
    for path in forbidden:
        print(f"SZ5455d: forbidden tracked run output: {path!r}; only artifacts/ux/**/*.json readings may be tracked", file=sys.stderr)
    sys.exit(bool(forbidden))
