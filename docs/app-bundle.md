# Build a macOS App

On macOS, with the repository's Rust, Node/npm and pnpm tools installed:

```sh
just app-bundle
```

This installs the frozen workspace dependencies, builds the webview and native helpers,
prepares the pinned Node/SDK sidecar, and invokes Tauri CLI 2.12.4. It produces the
host-architecture `target/<rust-host>/release/bundle/macos/roundup.app`:

```text
roundup.app/Contents/
├── MacOS/
│   ├── roundup
│   ├── rupd
│   ├── rup
│   ├── terminal-owner
│   ├── extensions/
│   │   ├── index.json      (Extensions to Add, XM2; empty)
│   │   ├── hum/            (rup-extension.json, package.json, dist/, defaults/)
│   │   ├── jira/           (rup-extension.json, package.json, dist/)
│   │   └── really/         (rup-extension.json, package.json, dist/)
│   └── sidecar/
│       ├── node
│       ├── list.mjs
│       ├── package.json
│       ├── NOTICES.md
│       ├── NODE-LICENSE
│       └── node_modules/
└── Resources/
```

Tauri's `bundle.externalBin` removes the target suffixes from preparation inputs.
Its `bundle.macOS.files` copies the complete sidecar to `Contents/MacOS/sidecar`,
where the existing Daemon locator reads it. The App's existing `Config::locate`
finds the adjacent Daemon and Terminal owner. No runtime lookup uses the checkout.
`tools/sidecar/bundle.sh` supplies checksum-verified Node 22.23.3, the locked SDK,
and notices, dereferencing workspace links before Tauri copies the directory. Node keeps
the signature nodejs.org gave it: `just app-bundle` fails when the built App's `sidecar/node`
does not verify as the Node.js Foundation's (EP35).

The opt-in `apps/desktop/src-tauri/tauri.bundle.conf.json` keeps generated inputs out of
plain Cargo and mock-runtime builds. `just app` and `just app-release <project>`
keep their unbundled behavior. This local recipe passes `--no-sign`; Tauri owns
assembly and supports signing integration. Signing, notarization, publishing,
universal binaries and platform appearance variants are outside this command.

rupd loads `extensions/` beside it as the built-in Extension folder (HU29) and runs each
Extension with the `sidecar/node` beside it, so the App needs no Node on the user's `PATH`;
`ROUNDUP_BUNDLED_EXTENSIONS` names another folder. A build run from a checkout loads none unless `ROUNDUP_BUNDLED_EXTENSIONS` names a folder; it then uses the Node on `PATH`. hum's `dist/index.js` is built by esbuild with its
dependencies inlined, so the folder holds no `node_modules`; really's and jira's are built the same way. `just app-bundle` writes `extensions/index.json` from the shipped manifests, an empty list today, because it holds only Extensions to Add and hum, jira and really show as Bundled rows; `extension.available` drops any bundled name and reads it with no network (XM2). hum, jira and really are off in every Project until the owner turns them on (HU9, XM13, JR22).

## Observe the extracted bundle

```sh
just app-bundle-check target/<rust-host>/release/bundle/macos/roundup.app
```

The observer requires `cargo-nextest` and copies the actual bundle to a fresh temporary directory. It requires
all four executables, the runtime and notices, refuses external sidecar symlinks,
imports the SDK using that extracted Node, and requires `extensions/hum/`, `extensions/jira/` and `extensions/really/`, loads each module with that Node, and checks that `index.json` lists none of them. It runs the U4547e recovery and D5 attached-shutdown tests (`reopen`) against the
extracted helpers. The Daemon fixture removes CLI and sidecar lookup overrides in this
mode; only its fake local vendor program, isolated Project/data and socket are configured.
The App ships no herdr-core (ADR 0012), so the observer builds the test-support core and
puts it first on `PATH` as `herdr-core`, as the fake vendor program stands in for `claude`.
Test compilation still requires this checkout; executing the packaged helpers and
importing the sidecar do not.

This is a build/process observation, needs no window or logged-in vendor, and can
run on a macOS CI runner. It does not replace #4802's remaining Agent recovery and
distinct-socket work. Each failure stops the command with a nonzero exit status.

## Reuse

The installed Tauri 2.12.1, tauri-build 2.7.1 and tauri-utils 2.10.1 already own App
configuration and runtime embedding. The recipe selects the maintained
[Tauri CLI/bundler](https://github.com/tauri-apps/tauri/releases/tag/tauri-cli-v2.12.4)
(released 2026-10-21). Its [sidecar contract](https://v2.tauri.app/develop/sidecar/)
and [configuration](https://v2.tauri.app/reference/config/) provide `externalBin`
and `macOS.files`; no custom App assembler or locator is needed.

[CrabNebula cargo-packager](https://github.com/crabnebula-dev/cargo-packager)
was also considered ([0.11.8 release](https://github.com/crabnebula-dev/cargo-packager/releases/tag/%40crabnebula/packager-v0.11.8),
2025-11-27; repository updated 2026-10-28). It supports macOS bundles but does not
consume Tauri's `bundle.externalBin`/`macOS.files` configuration or its build hooks;
using it would require a second packaging configuration and signing entry point,
which this work order excludes. Preparation uses existing Cargo, the pinned sidecar
helper and platform file copying; extraction uses Python's standard `shutil` and
`tempfile`, with existing scenario tests supplying the process observers.
