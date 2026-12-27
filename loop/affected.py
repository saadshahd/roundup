#!/usr/bin/env python3
"""L89: the tests a diff reaches. Usage: loop/affected.py rust|web|boxd|ping|first|spec|mac|chromium|web-count|release [base]
| plan <base> <rust base> | shards <count|all> | release-reads <Cargo depfile>
| rust-targets <test id>... | rust-helpers [nextest args] | rust-contracts [nextest args]
| rust-lane <nextest profile> [base]

Prints `all` when no base is given or the diff since <base> can move any test; else one line per selection: for `rust`
the cargo selection of the tests to run (`-p <crate>` runs a crate's whole suite; `-p <crate> --test <binary>` compiles
only that binary, for a diff of test files alone; T7188b), for `web` the files that still exist, as absolute paths, to pass
`vitest related`. The `boxd` selector prints `all` only for runner, integration or package-configuration changes, and
the `ping` selector (CI7295h) only when the diff reaches `mac-clippy`'s ping round trip or its guard observers. The diff
runs from where HEAD forked from <base> to the working tree, untracked files included, so a Builder's uncommitted change
counts. The `first` selector (CI7297b) prints the web test files the diff changes, existing ones only, and nothing else.
The `spec` selector (SPL2) prints every changed path when all lie in `scenarios/`, and nothing otherwise.
The `mac` selector (CI9193a) prints `true`, or nothing when no macOS test or ping reaches the diff. The `chromium`
selector (CI7295h) prints the parts of the `chromium` job whose inputs the diff changes: `browser`, `held`, `faults`, `entry`, `lint`.
The `release` selector (C9b) prints the changed paths the release `rupd` can read;
`release-reads` fails, naming each, when Cargo's depfile of that build names a file the selector leaves out.
The `plan` command prints the outputs of `check`'s `plan` job (`name=value` lines) from one read of the diff, the crates and
the App's files; the Rust outputs take their own base, empty when an experiment builds every crate; `rust_lanes` is the `rust` job's matrix.
The `web-count` selector (CI7295a) prints the shards a web run of the diff needs, from a text scan that starts no node.
No output: no test reaches the diff. Exit 2: bad usage; a failed git call or an unreadable manifest exits non-zero. The crates
and their features come from the `Cargo.toml` files, so no command here needs a Rust toolchain.

T7188a: `rust-targets` prints the same lines for test ids: `-p <crate> --test <binary>` (`--lib`, `--bin <name>`) for each target
that holds a `fn` whose name starts with an id, else every crate, with a notice on stderr. A selection of `--test` and
`--bin` targets that starts a helper binary adds one integration test of each helper crate, so that one build makes both.
T7188c: `rust-helpers` prints the `cargo build` arguments for the helper binaries that the `cargo nextest run` arguments
start and do not build themselves, else `skip`.
`rust-contracts` prints `fresh` when the `cargo nextest run` arguments select the `contracts` crate, else `skip`.
L89: `rust-lane` prints the `cargo nextest run` arguments that build only the test binaries a CI lane's profile names and the
diff reaches, with the helper binaries they start; no output: nothing to run."""
from functools import cache
import json
import math
import os
from pathlib import Path
import re
from statistics import median
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parent.parent
# The toolchains, lockfiles, runner setup and commands every test runs under.
EVERYTHING = ('Cargo.toml', 'Cargo.lock', 'rust-toolchain', 'rust-toolchain.toml', '.cargo/', '.config/nextest.toml',
              'package.json', 'pnpm-lock.yaml', 'pnpm-workspace.yaml', '.npmrc', 'tsconfig.json', 'justfile',
              '.github/actions/setup/', '.github/workflows/check.yml', 'loop/affected.py', 'loop/keep-going.sh')
CRATE_READS = {
    'packages/contracts/': ('contracts',), 'packages/sidecar/': ('agents', 'rupd', 'perf'),
    'tools/contracts/fixtures/': ('contracts',), 'tools/gpu-terminal-verify/fixtures.py': ('gpu-terminal-engine',),
    'tools/sidecar/bundle.sh': ('rupd', 'rup', 'perf'), 'extensions/': ('agents', 'rupd'), 'spikes/': ('agents',),
    'proofs/messages/model.bend': ('messages',), 'docs/timers.md': ('rupd',), 'scenarios/machine-channel.md': ('rup',),
    'apps/desktop/src/app/seam.ts': ('rup',), 'apps/desktop/src/boards/library/': ('boards',),
    'apps/desktop/src/keys/reservedKeys.json': ('gpu-terminal-host', 'native'),
    'apps/desktop/src/rail/placement.json': ('agents',), 'apps/desktop/src/state/': ('rupd', 'perf'),
    'apps/desktop/src/terminal/nativeProtocol.ts': ('desktop',), 'apps/desktop/src/testing/realModel.ts': ('rup',),
    'apps/desktop/src/tokens.css': ('rupd',), 'apps/desktop/vite.config.ts': ('desktop',),
    'apps/desktop/src-tauri/build_stamp.rs': ('rup',), 'apps/desktop/src-tauri/src/commands.rs': ('rup',),
    'apps/desktop/src-tauri/src/idle.rs': ('rup',), 'apps/desktop/src-tauri/src/window.rs': ('rup',),
    'apps/desktop/src-tauri/src/lib.rs': ('rup',), 'apps/desktop/src-tauri/tauri.conf.json': ('rupd',),
    'crates/rpc/src/error.rs': ('contracts',), 'crates/rup/src/mcp.rs': ('agents',),
    'crates/rup/tests/common/': ('desktop',), 'crates/rup/tests/e2e/': ('rupd',), 'crates/rupd/src/': ('agents',)}
TESTS_READERS = {('rpc', ('--test', 'tp11049b')): 'crates/rpc/tests/tp11049b.rs',
                 ('rupd', ('--test', 'spawned_daemon')): 'crates/rupd/tests/sweep_rupd_harness.rs'}
# CI7438a: browser tests serve App files through Vite, outside vitest's module graph, so `vitest related` cannot select
# them. `Served` finds, per test that reaches Chrome or the App server, the files it serves: a `.html` page named in the
# test or in a helper of its import closure that imports a browser module, with the page's `<script src>` entries; an
# `import('/src/…')` or `fetch('/src/…')` string; and `harness.html` when its imports reach `appServer.ts` other than
# through `chromePage.ts`. A test is selected when a changed file lies in the static-import closure of what it serves.
# CI7438b: `served_problems` names a reference it cannot resolve and a Chrome test with no served file that `UNSERVED`
# does not list. The browser module names are read from `browserTests.ts`, which holds them. The App's other files (its config, its HTML), the contracts the App imports and the documents tests
# read from disk reach every test.
APP = 'apps/desktop/'
TAURI = APP + 'src-tauri/'
WEB_EVERYTHING = ('packages/contracts/', 'docs/wireframes.md', 'docs/design-system.md', 'scenarios/app.md')
# Tests that read the App's source files as text (a directory listing plus a file read) are outside vitest's module graph,
# so a change to any App source file reaches each; the same holds for a Rust test naming the App's `src` folder.
WEB_SCAN = re.compile(r'\b(readdirSync|globSync)\(')
# The module every web test that starts a real `rupd` imports.
DAEMON = 'apps/desktop/src/testing/realDaemonPlugin.ts'
# Web tests that read a folder outside the App from disk: a change under the folder reaches each.
WEB_READS = {'artifacts/ux/': ('apps/desktop/src/testing/captures.test.ts',)}
# Tests that reach Chrome and serve no file the scan can name, each with its reason (CI7438b).
UNSERVED = {
    'apps/desktop/src/app/u23_layout.test.ts': 'reads Chrome\'s path and executable only',
    'apps/desktop/src/testing/u26_chromePage.test.ts': 'drives `chromePage` itself on its own fixed document',
    'apps/desktop/src/testing/u26_chromePage_pipe.test.ts': 'drives `chromePage` itself over a fake DevTools pipe',
    'apps/desktop/src/testing/u445_chromePage.test.ts': 'drives `chromePage` itself on an exiting Chrome',
}
BROWSER_TESTS = 'apps/desktop/src/testing/browserTests.ts'
HARNESS = 'apps/desktop/harness.html'
IMPORT = re.compile(r'\b(?:from|import)\s*\(?\s*["\'](\.[^"\']*)["\']')
SUFFIXES = ('', '.ts', '.tsx', '/index.ts', '/index.tsx')
PAGE = re.compile(r'(?:["\'`]|\})(/[^"\'`\s?#]*\.html)\b')
SCRIPT_SRC = re.compile(r'<script\b[^>]*\bsrc="([^"]+)"')
SERVED_CALL = re.compile(r'\b(?:import|fetch)\(\s*["\'`](/src/[^"\'`]*)')
# L121: the prepared runner, its callers and the package/CI configuration its regressions execute under.
BOXD_READS = ('loop/agent-runners/', 'loop/builder.py', 'loop/affected.py',
              '.github/workflows/', '.github/actions/setup/', '.github/actionlint.yaml',
              'package.json', 'pnpm-lock.yaml', 'pnpm-workspace.yaml', '.npmrc', 'justfile',
              'AGENTS.md', 'scenarios/loop-boxd.md')

# CI7295h: `mac-clippy`'s `rup ping` round trip and the N7/N8 guard observers after it start the `rupd` and `rup` the job
# builds, which `desktop` starts and bundles as the App, and read these files.
PING_CRATES = {'rupd', 'rup', 'desktop'}
PING_READS = ('loop/ci-ping.sh', 'loop/app-data.py', 'loop/app-data.test.py', 'loop/launch-sites.test.py',
              'loop/launch-sites.json', 'loop/launch-references.json',
              'loop/launch-references-rupd.json', '.github/workflows/pre.yml')
MAC_READS = ('tools/ghostty-vt/',)

FAULTS = 'tools/chromium-faults/'
CHROMIUM_PARTS = {'browser': (FAULTS,), 'held': (FAULTS,), 'faults': (FAULTS,),
                  'entry': (APP, 'packages/contracts/', 'tools/release/', 'GLOSSARY.md'), 'lint': ('packages/', 'tools/', 'extensions/')}
WARM = APP + 'src/testing/warmChrome.ts'

# C9b: what the release `rupd` and its size check read beside the sources of its crates.
RELEASE_READS = ('Cargo.toml', 'Cargo.lock', 'rust-toolchain', 'rust-toolchain.toml', '.cargo/', 'justfile', 'vendor/',
                 'apps/desktop/src/boards/library/', 'packages/contracts/generated/', '.github/actions/setup/',
                 '.github/workflows/check.yml', '.github/ci/release-size.sh',
                 'tools/release/check.py', 'loop/affected.py')

# T7188: what a test target's source reads from a helper binary built beside the test binaries (`rupd`, `rup`, the `terminal`
# test core): one Cargo builds for it (`CARGO_BIN_EXE_`), a sibling of a binary (`with_file_name("rup")`) or a path to one.
HELPERS = re.compile(r'CARGO_BIN_EXE_|with_file_name\("|join\("(?:rupd?|terminal)"\)|herdr-core-test')
# What rustc follows from a Rust file: `mod name;` with the attributes before it, and `include!("file")`.
MODULE = re.compile(r'((?:#\[[^\]]*\]\s*)*)(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;')
PATH_ATTRIBUTE = re.compile(r'\bpath\s*=\s*"([^"]+)"')
INCLUDE = re.compile(r'\binclude!\(\s*"([^"]+)"')
TEST_ONLY = re.compile(r'#\[cfg\(test\)\]')
LIBRARIES = {'lib', 'rlib', 'dylib', 'cdylib', 'staticlib', 'proc-macro'}
RUST_SECONDS = '.github/ci/rust-seconds.json'
BINARY_S = 1.5
RUST_LANE_S = 75
# L89: a lane's nextest profile names its test binaries: `binary_id(=<crate>)` a crate's library tests,
# `binary_id(=<crate>::bin/<name>)` a binary's and `binary_id(=<crate>::<name>)` an integration test's; `package(<crate>)`
# names every test binary of a crate.
BINARY_ID = re.compile(r'binary_id\(=([\w-]+)(?:::(bin/)?([\w-]+))?\)')
PACKAGE = re.compile(r'package\(([\w-]+)\)')
# The crates whose binaries tests start (`HELPERS`): building one of a crate's integration tests builds its binaries too.
HELPER_CRATES = ('rupd', 'rup', 'terminal')

# CI7295a: a full web run in this many shards keeps each one's modelled time under 520 s (`shardCount` of
# apps/desktop/src/testing/shardSequencer.ts); it caps a PR's count, which check's `plan` sizes by measured time.
# 2026-12-18 40-slot replay: 16 web + 5 repacked Rust shards cut burst 31 -> 21 (-32%) while staying safely under observe.py's 720 s cap.
MAX_SHARDS = 16


def shards(count):
    """The web shard numbers for `count` shards, or 'all': at least one, at most MAX_SHARDS."""
    return list(range(1, (MAX_SHARDS if count == 'all' else min(MAX_SHARDS, max(1, count))) + 1))


def under(path, prefixes):
    """Whether `path` is one of `prefixes` or lies in one ending in `/`."""
    return any(path == prefix or prefix.endswith('/') and path.startswith(prefix) for prefix in prefixes)


def crates(changed, workspace):
    """The crates whose tests the changed paths reach, given each crate's folder and the workspace crates it depends on
    (`workspace`, name -> (folder, names)): each crate holding or reading one, and each crate depending on those,
    dev-dependencies included; 'all' when one can move any test, or lies in `vendor/` or in a folder of `crates/` no crate holds."""
    if any(under(path, EVERYTHING) for path in changed):
        return 'all'
    reached = set()
    for path in changed:
        holders = {name for name, (folder, _) in workspace.items() if path.startswith(folder + '/')}
        if not holders and (path.startswith('vendor/') or path.startswith('crates/') and path.count('/') > 1):
            return 'all'
        reached |= holders | {name for prefix, names in CRATE_READS.items() if under(path, [prefix]) for name in names}
    while dependants := {name for name, (_, deps) in workspace.items() if deps & reached} - reached:
        reached |= dependants
    return sorted(reached)


def web(changed, root=ROOT):
    """The paths to pass `vitest related` for the web tests the changed paths reach: each changed App source file, each
    test reading a changed folder, and the real-`rupd` fixture when a crate changed; 'all' when one can move any test:
    an App file outside `src/`, a toolchain file, a contract or a document tests read."""
    app = [path for path in changed if path.startswith(APP) and not path.startswith(TAURI)]
    if any(under(path, EVERYTHING + WEB_EVERYTHING) for path in changed) or not all(path.startswith(APP + 'src/') for path in app):
        return 'all'
    return sorted(set(app) |
                  {test for prefix, tests in WEB_READS.items() if any(under(path, [prefix]) for path in changed)
                   for test in tests} |
                  set(served_tests(changed, root)) |
                  ({DAEMON} if any(path.startswith(('crates/', TAURI)) for path in changed) else set()))


def first(changed):
    """CI7297b: the changed web test files that still exist, as repository paths, and no other file."""
    return sorted(path for path in changed if path.startswith(APP + 'src/') and re.search(r'\.test\.tsx?$', path)
                  and (ROOT / path).is_file())


def spec(changed):
    """SPL2: every changed path, when all of them lie in `scenarios/`, else nothing."""
    from spec_only import only_scenarios
    return sorted(changed) if only_scenarios(changed) else []


def app_scans(changed):
    """The tests that scan the App's source files as text, when a changed path lies in them: each test file in
    `apps/desktop/src/` that lists a directory and reads a file, as repository paths."""
    if not any(path.startswith(APP + 'src/') for path in changed):
        return []
    return sorted(path.relative_to(ROOT).as_posix() for path in (ROOT / APP / 'src').rglob('*.test.ts*')
                  if WEB_SCAN.search(text := path.read_text()) and 'readFileSync' in text)


class Served:
    """CI7438a: the served closure of each web test under `root`, on a text scan that starts no node and no browser."""

    def __init__(self, root):
        self.root, self.texts, self.edges, self.closures = root, {}, {}, {}
        names = re.search(r'BROWSER_MODULES\s*=\s*\[([^\]]*)\]', (root / BROWSER_TESTS).read_text())
        modules = [APP + name for name in re.findall(r'"([^"]+)"', names.group(1))]
        self.chrome, self.server = (next(m for m in modules if m.endswith(f'/{stem}.ts')) for stem in ('chromePage', 'appServer'))
        self.modules = set(modules)

    def text(self, path):
        if path not in self.texts:
            self.texts[path] = (self.root / path).read_text()
        return self.texts[path]

    def resolve(self, origin, specifier):
        """The repository path of the file `specifier` names from `origin`, as `browserTests.ts` resolves it, or None."""
        base = os.path.normpath(os.path.join(os.path.dirname(origin), specifier))
        return next((base + suffix for suffix in SUFFIXES if (self.root / (base + suffix)).is_file()), None)

    def imports(self, path):
        """The files the relative imports of `path` name."""
        if path not in self.edges:
            self.edges[path] = [t for spec in IMPORT.findall(self.text(path)) if (t := self.resolve(path, spec))]
        return self.edges[path]

    def closure(self, entry, stop=()):
        """`entry` and every file its relative imports reach; a file in `stop` is kept and not read."""
        key = (entry, tuple(stop))
        if key not in self.closures:
            seen, todo = set(), [entry]
            while todo:
                path = todo.pop()
                if path in seen:
                    continue
                seen.add(path)
                if path not in stop and re.search(r'\.[jt]sx?$', path):
                    todo += self.imports(path)
            self.closures[key] = seen
        return self.closures[key]

    def page(self, path):
        """A served page, its `<script src>` entries and their import closures, or None for a missing page."""
        if not (self.root / path).is_file():
            return None
        files = {path}
        for src in SCRIPT_SRC.findall(self.text(path)):
            entry = self.resolve(path, src) if src.startswith('.') else self.resolve('', APP + src.lstrip('/'))
            files |= self.closure(entry) if entry else set()
        return files

    def serve(self, test):
        """(the files `test` serves, its unresolved references, whether it reaches Chrome or the App server)."""
        reach = self.closure(test)
        if not reach & self.modules:
            return set(), [], False
        served, problems = set(), []
        for path in sorted(reach):
            if path in self.modules or not re.search(r'\.tsx?$', path):
                continue
            if path != test and not self.modules & set(self.imports(path)):
                continue
            text = self.text(path)
            for page in PAGE.findall(text):
                files = self.page(APP + page.lstrip('/'))
                served |= files or set()
                problems += [] if files else [f'{path}: the page {page} is no file']
            for ref in SERVED_CALL.findall(text):
                target = None if '$' in ref else self.resolve('', APP + ref)
                served |= self.closure(target) if target else set()
                problems += [] if target else [f'{path}: the served module {ref} resolves to no file']
        if self.server in self.closure(test, stop=(self.chrome,)):
            served |= self.page(HARNESS) or set()
        return served, problems, True


@cache
def served_scan(root):
    """The one `Served` scan of `root` that the selectors of a run share."""
    return Served(root)


@cache
def tests_under(root):
    return sorted(p.relative_to(root).as_posix() for p in (root / APP / 'src').rglob('*.test.ts*'))


def served_tests(changed, root=ROOT):
    """CI7438a: the web tests that serve a file of `changed`, as repository paths."""
    if not any(path.startswith(APP + 'src/') for path in changed):
        return []
    scan = served_scan(root)
    return [test for test in tests_under(root) if scan.serve(test)[0] & set(changed)]


def served_problems(root=ROOT):
    """CI7438b: one line per served reference the scan cannot resolve, and per test that reaches Chrome and serves
    nothing while `UNSERVED` does not list it."""
    scan, problems = Served(root), set()
    for test in tests_under(root):
        served, found, chrome = scan.serve(test)
        problems |= set(found)
        if chrome and not served and not found and test not in UNSERVED:
            problems.add(f'{test}: reaches Chrome and serves no file; list it in UNSERVED with its reason')
    return sorted(problems)


def boxd(changed):
    """Select the runner regressions only when their code, callers or execution configuration can change."""
    return 'all' if any(under(path, BOXD_READS) for path in changed) else []


def ping(changed, meta, root):
    """Select the ping round trip and its guard observers when a crate they start, or one it depends on, or a file they
    read can change. A diff only integration tests read changes no binary they start."""
    if (files := test_files(changed, meta, root)) and all(flags[0] == '--test' for _, flags in files):
        return []
    reached = crates(changed, workspace(meta))
    return 'all' if reached == 'all' or PING_CRATES & set(reached) or any(under(path, PING_READS) for path in changed) else []


def chromium(changed, root=ROOT):
    """CI7295h: the parts of the `chromium` job (`CHROMIUM_PARTS`) the changed paths reach."""
    if any(under(path, EVERYTHING) for path in changed):
        return list(CHROMIUM_PARTS)
    reached = {part for part, reads in CHROMIUM_PARTS.items()
               if any(under(path, reads) and not path.startswith(TAURI) for path in changed)}
    app = {path for path in changed if path.startswith((APP, 'packages/contracts/')) and not path.startswith(TAURI)}
    if app and 'browser' not in reached:
        scan = served_scan(root)
        page = scan.page(HARNESS) | scan.closure(WARM)
        if any(not path.startswith(APP + 'src/') or path.endswith('.css') or path in page for path in app):
            reached |= {'browser', 'held'}
    return [part for part in CHROMIUM_PARTS if part in reached]


def release(changed, meta, root):
    """C9b: the changed paths the release `rupd` can read: those of `RELEASE_READS`, and every file of `rupd` or of a crate it
    builds with, but one of the crate's `tests/` folder or a Rust file only a `#[cfg(test)] mod` declares. A file no crate
    declares counts, so a deleted one does. The size step holds this to what Cargo read (`release_unselected()`)."""
    packages, built = {package['name']: package for package in meta['packages']}, set()
    pending = ['rupd']
    while pending:
        crate = pending.pop()
        if crate not in built:
            built.add(crate)
            pending += [dep['name'] for dep in packages[crate]['dependencies'] if dep['name'] in packages and not dep['dev']]
    unread = set()
    for crate in built:
        entries = [Path(target['src_path']).relative_to(root) for target in packages[crate]['targets'] if target['kind'] != ['test']]
        with_tests, without = (set().union(*(modules(root, entry, tests) for entry in entries)) for tests in (True, False))
        unread |= with_tests - without
    folders = tuple(f'{workspace(meta)[crate][0]}/' for crate in built)
    tests = tuple(f'{folder}tests/' for folder in folders)
    return [path for path in changed if under(path, RELEASE_READS)
            or path.startswith(folders) and not path.startswith(tests) and path not in unread]


def release_unselected(depfile):
    """C9b: the files that Cargo's `depfile` says the release build read, but did not make, and `release()` would not select."""
    made = Path(depfile).resolve().parent
    text = Path(depfile).read_text().split(': ', 1)[1].replace('\\ ', '\0')
    paths = {Path(os.path.normpath(ROOT / name.replace('\0', ' '))) for name in text.split()}
    read = {path.relative_to(ROOT).as_posix() + '/' * path.is_dir() for path in paths if made not in path.parents}
    return sorted(read - set(release(read, metadata(), ROOT)))


# CI7295a: the time model of apps/desktop/src/testing/shardSequencer.ts, which places the files; the count only sizes the
# matrix, and vitest selects each shard's tests.
SHARD_BUDGET_S = 520
FILE_SETUP_S = 2
PARALLEL_FILES = 2
SERIAL_WEIGHT = 1.3


def web_count(changed, root=ROOT):
    """CI7295a: the shards for the web tests a diff reaches: every test whose import closure or served files hold a changed
    file, by measured seconds, a test that reaches Chrome counted as running alone; 'all' when `web()` is."""
    selected = web(changed, root)
    if selected == 'all':
        return selected
    if not (chosen := {*selected, *app_scans(changed)}):
        return 0
    scan = served_scan(root)
    seconds = json.loads((root / APP / 'src/testing/shardDurations.json').read_text())
    usual, total = median(seconds.values()), 0
    for test in tests_under(root):
        reach = scan.closure(test)
        if reach & chosen:
            total += (seconds.get(test.removeprefix(APP), usual) + FILE_SETUP_S) * (SERIAL_WEIGHT if reach & scan.modules else 1 / PARALLEL_FILES)
    return math.ceil(total / SHARD_BUDGET_S)


def dependencies(manifest, inherited):
    """Every dependency a crate's manifest names, as Cargo's metadata lists them: normal, build and dev ones, for every
    platform, optional ones included, under the package's own name when the manifest renames it (`key` is that name)."""
    found = []
    for target, table in ((None, manifest), *sorted(manifest.get('target', {}).items())):
        for kind in ('dependencies', 'dev-dependencies', 'build-dependencies'):
            for key, own in sorted(table.get(kind, {}).items()):
                own = own if isinstance(own, dict) else {}
                shared = inherited.get(key, {}) if own.get('workspace') else {}
                shared = shared if isinstance(shared, dict) else {}
                found.append({'name': shared.get('package') or own.get('package') or key, 'key': key,
                              'dev': kind == 'dev-dependencies', 'path': shared.get('path') or own.get('path'), 'optional': own.get('optional', False),
                              'target': target, 'features': [*shared.get('features', []), *own.get('features', [])],
                              'default': shared.get('default-features', own.get('default-features', True))
                              or own.get('default-features', False)})
    return found


def targets_in(folder, manifest):
    """The library, binaries and integration tests Cargo finds for the crate in `folder`: those its manifest names, then
    each file of the standard folders whose name and path none of them takes."""
    package, found = manifest['package'], []
    if (lib := manifest.get('lib')) is not None or package.get('autolib', True) and (folder / 'src/lib.rs').is_file():
        lib = lib or {}
        kind = lib.get('crate-type') or (['proc-macro'] if lib.get('proc-macro') else ['lib'])
        found.append({'kind': kind, 'name': lib.get('name', package['name'].replace('-', '_')),
                      'src_path': str(folder / lib.get('path', 'src/lib.rs')), 'test': lib.get('test', True)})
    for kind, standard in (('bin', 'src/bin'), ('test', 'tests')):
        files = [path for path in sorted((folder / standard).glob('*')) if not path.name.startswith('.')]
        inferred = {path.stem: path for path in files if path.suffix == '.rs' and path.is_file()}
        inferred |= {path.name: path / 'main.rs' for path in files if (path / 'main.rs').is_file()}
        if kind == 'bin' and (folder / 'src/main.rs').is_file():
            inferred[package['name']] = folder / 'src/main.rs'
        named = {target['name']: {**target, 'path': folder / target['path'] if 'path' in target else inferred[target['name']]}
                 for target in manifest.get(kind, [])}
        if package.get(f'auto{kind}s', True):
            taken = {target['path'] for target in named.values()}
            named |= {name: {'path': path} for name, path in inferred.items() if name not in named and path not in taken}
        found += [{'kind': [kind], 'name': name, 'src_path': str(target['path']), 'test': target.get('test', True),
                   'required-features': target.get('required-features', [])} for name, target in named.items()]
    return found


@cache
def metadata(root=ROOT):
    """The workspace as `cargo metadata` describes it, read from the manifests: its crates, their targets, features and
    dependencies. A path dependency inside the workspace that `exclude` does not name is a member, as in Cargo."""
    top = tomllib.loads((root / 'Cargo.toml').read_text())['workspace']
    excluded = tuple(f'{path}/' for path in top.get('exclude', []))
    inherited = {key: {**dep, 'path': root / dep['path']} if 'path' in dep else dep
                 for key, dep in top.get('dependencies', {}).items()}
    todo = [path.parent for member in top['members'] for path in sorted(root.glob(f'{member}/Cargo.toml'))]
    packages = {}
    while todo:
        folder = todo.pop(0)
        if folder in packages:
            continue
        manifest = tomllib.loads((folder / 'Cargo.toml').read_text())
        listed = dependencies(manifest, inherited)
        features = {**manifest.get('features', {})}
        explicit = {value for values in features.values() for value in values if value.startswith('dep:')}
        for dep in listed:
            if dep['optional'] and f'dep:{dep["key"]}' not in explicit:
                features.setdefault(dep['key'], [f'dep:{dep["key"]}'])
        packages[folder] = {'name': manifest['package']['name'], 'manifest_path': str(folder / 'Cargo.toml'),
                            'dependencies': listed, 'features': features, 'targets': targets_in(folder, manifest)}
        near = [Path(os.path.normpath(folder / dep['path'])) for dep in listed if dep['path']]
        todo[:0] = [path for path in near if path.is_relative_to(root)
                    and not f'{path.relative_to(root).as_posix()}/'.startswith(excluded)]
    return {'workspace_root': str(root), 'packages': list(packages.values())}


def workspace(meta):
    """Each workspace crate's folder, relative to the repository root, and the workspace crates it depends on,
    dev-dependencies included."""
    names = {package['name'] for package in meta['packages']}
    return {package['name']: (Path(package['manifest_path']).parent.relative_to(meta['workspace_root']).as_posix(),
                              {dep['name'] for dep in package['dependencies']} & names)
            for package in meta['packages']}


@cache
def source(path):
    """The text of a Rust file."""
    return path.read_text()


@cache
def declared_files(path):
    """What rustc follows from the Rust file `path`: its `(attributes, name)` modules and its `include!` files."""
    text = source(path)
    return MODULE.findall(text), INCLUDE.findall(text)


@cache
def modules(root, entry, tests=True):
    """The repository paths of the Rust files rustc reads for the crate root `entry`: the file, each `mod name;` as rustc
    resolves it (a `#[path]` is relative to the declaring file's folder; a file that is no crate root or `mod.rs` keeps its
    modules in the folder named for it) and each `include!("file")`. A file that does not exist is left out, and so is a
    `#[cfg(test)] mod` where `tests` is false."""
    seen, pending = set(), [(Path(entry), True)]
    while pending:
        path, owns_folder = pending.pop()
        if path in seen or not (root / path).is_file():
            continue
        seen.add(path)
        named, included = declared_files(root / path)
        folder = path.parent if owns_folder else path.parent / path.stem
        for attributes, name in named:
            if not tests and TEST_ONLY.search(attributes):
                continue
            if declared := PATH_ATTRIBUTE.search(attributes):
                pending.append((Path(os.path.normpath(path.parent / declared[1])), True))
            else:
                pending += [(folder / f'{name}.rs', False), (folder / name / 'mod.rs', True)]
        pending += [(Path(os.path.normpath(path.parent / name)), True) for name in included]
    return frozenset(path.as_posix() for path in seen)


def test_targets(meta, root):
    """Each target of the workspace `cargo nextest` can run, as `(crate, cargo flags, Rust files it reads)`: the flags
    are `--lib`, `--bin <name>` or `--test <name>`."""
    found = []
    for package in meta['packages']:
        for target in package['targets']:
            kinds = set(target['kind'])
            if kinds & LIBRARIES:
                flags = ('--lib',)
            elif kinds & {'bin', 'test'}:
                flags = ('--bin' if 'bin' in kinds else '--test', target['name'])
            else:
                continue
            entry = Path(target['src_path']).resolve().relative_to(root)
            found.append((package['name'], flags, modules(root, entry)))
    return found


def targets_of(ids, targets, root):
    """T7188a: for each test id, the `(crate, cargo flags)` targets that read a file holding a `fn` whose name starts with
    the id; no target for an id no `fn` of the workspace starts with."""
    return {test_id: {(crate, flags) for crate, flags, files in targets
                      if any(re.search(rf'\bfn\s+{re.escape(test_id)}', source(root / file)) for file in files)}
            for test_id in ids}


def selection(chosen):
    """The selection lines for `(crate, cargo flags)` pairs: `-p <crate>`, then the flags."""
    return [' '.join(('-p', crate, *flags)) for crate, flags in chosen]


def test_files(changed, meta, root):
    """T7188b: the `(crate, cargo flags)` targets that read the changed paths, when every one is a Rust file in a crate's
    `tests/` folder that some target reads and no crate's tests read at run time (`CRATE_READS`); None for any other
    diff, which reaches whole crates (`crates()`)."""
    folders = tuple(f'{folder}/tests/' for folder, _ in workspace(meta).values())
    if not changed or not all(path.endswith('.rs') and path.startswith(folders) and not under(path, CRATE_READS)
                              for path in changed):
        return None
    targets = test_targets(meta, root)
    reached = [{(crate, flags) for crate, flags, files in targets if path in files} for path in changed]
    return sorted(set.union(*reached)) if all(reached) else None


def rust(changed, meta, root):
    """`all`, or the selection lines of the Rust tests the changed paths reach: the whole crates `crates()` finds, unless
    the paths are test files alone (`test_files()`)."""
    reached = crates(changed, workspace(meta))
    if reached == 'all':
        return reached
    return selection(test_files(changed, meta, root) or [(crate, ()) for crate in reached])


def rust_targets(ids):
    """T7188a: prints the selection lines of the test ids, or every crate with a notice when an id names no `fn`; exit 2
    for an id that is no Rust name."""
    if not all(re.fullmatch(r'\w+', test_id) for test_id in ids):
        print('rust-targets: a test id is letters, digits and underscores', file=sys.stderr)
        return 2
    meta = metadata()
    targets = test_targets(meta, ROOT)
    held = targets_of(ids, targets, ROOT)
    if missing := [test_id for test_id, group in held.items() if not group]:
        print(f'rust-targets: no test fn starts with {", ".join(missing)}: every crate compiles', file=sys.stderr)
        chosen = [(crate, ()) for crate in workspace(meta)]
    else:
        chosen = sorted(set().union(*held.values()))
        # An anchor's `--test` flag would narrow a whole crate, and `--lib` would add every anchored crate's unit tests.
        if all(flags[0] != '--lib' for _, flags in chosen) and helpers(' '.join(selection(chosen)).split(), meta, ROOT):
            chosen = sorted(set(chosen) | anchors(chosen, targets, ROOT))
    print('\n'.join(selection(chosen)))
    return 0


def selected(args):
    """What the `cargo nextest run` arguments `args` select, as `(crates, target flags, every crate, excluding)`: `-p`,
    `--lib`, `--bin`, `--test`, `--workspace` and `--exclude` select; other arguments do not."""
    packages, wanted, every, excluding = set(), set(), False, False
    words = iter(args)
    for word in words:
        option, _, value = word.partition('=')
        if option == '--exclude':
            excluding = True
        elif option in ('--workspace', '--all'):
            every = True
        elif option in ('-p', '--package'):
            packages.add(value or next(words, ''))
        elif option in ('--test', '--bin'):
            wanted.add((option, value or next(words, '')))
        elif option == '--lib':
            wanted.add(('--lib',))
    return packages, wanted, every or not packages, excluding


def helpers(args, meta, root):
    """T7188c: the helper crates to build before the tests that the `cargo nextest run` arguments `args` select run. None
    unless they select every test, or the source of a selected target, or of a library of a workspace crate it depends on,
    reads a helper (`HELPERS`). Cargo builds a crate's binaries with its integration tests, under the run's own features,
    so a crate with a selected one is left out: a second build of it would compile its graph again under other features."""
    packages, wanted, every, excluding = selected(args)
    if excluding:
        return list(HELPER_CRATES)
    members = workspace(meta)
    chosen = set(members) if every else packages & set(members)
    targets = test_targets(meta, root)
    matched = [(crate, flags, held) for crate, flags, held in targets if crate in chosen and (not wanted or flags in wanted)]
    if wanted or not every:
        files = {file for _, _, held in matched for file in held}
        libraries = {crate for crate, _, _ in matched}
        while more := {dep for crate in libraries for dep in members[crate][1]} - libraries:
            libraries |= more
        files |= {file for crate, flags, held in targets if crate in libraries and flags == ('--lib',) for file in held}
        if not any(HELPERS.search(source(root / file)) for file in files):
            return []
    built = {crate for crate, flags, _ in matched if flags[0] == '--test'}
    return [crate for crate in HELPER_CRATES if crate not in built]


def build_args(crates):
    """The `cargo build` arguments for the helper binaries of `crates`; the `terminal` test core needs its feature."""
    feature = ['--features', 'terminal/test-support'] if 'terminal' in crates else []
    return [*(word for crate in crates for word in ('-p', crate)), *feature]


def contracts(args):
    """Whether the `cargo nextest run` arguments `args` select the `contracts` crate, which `crates()` reaches from a change
    to it or to its generated output."""
    packages, _, every, _ = selected(args)
    return every or 'contracts' in packages


def anchors(chosen, targets, root):
    """One integration test of each helper crate that `chosen` `(crate, cargo flags)` holds none of, from
    `(crate, cargo flags, files)` `targets`: the smallest whose name is the workspace's only one, since `--test <name>`
    builds every crate's test of that name."""
    size = {(crate, flags): sum((root / file).stat().st_size for file in files) for crate, flags, files in targets}
    names = [flags[-1] for _, flags in size if flags[0] == '--test']
    added = set()
    for helper in HELPER_CRATES:
        tests = [target for target in size if target[0] == helper and target[1][0] == '--test' and names.count(target[1][1]) == 1]
        if tests and not set(chosen) & set(tests):
            added.add(min(tests, key=lambda target: (size[target], target)))
    return added


def alternatives(expression):
    """The top-level `|` alternatives of a nextest filter expression, without the parentheses around the whole of each."""
    def bare(text):
        text = text.strip()
        while text.startswith('(') and closing(text) == len(text) - 1:
            text = text[1:-1].strip()
        return text

    text, parts, depth, start = bare(expression), [], 0, 0
    for index, char in enumerate(text):
        depth += {'(': 1, ')': -1}.get(char, 0)
        if char == '|' and depth == 0:
            parts.append(bare(text[start:index]))
            start = index + 1
    return parts + [bare(text[start:])]


def closing(text):
    """The index of the parenthesis that closes the one `text` starts with; ValueError when none does."""
    depth = 0
    for index, char in enumerate(text):
        depth += {'(': 1, ')': -1}.get(char, 0)
        if depth == 0:
            return index
    raise ValueError(f'unbalanced parentheses: {text}')


def binary_id(crate, flags):
    """nextest's id of the test binary of target `(crate, cargo flags)`."""
    return {'--lib': crate, '--bin': f'{crate}::bin/{flags[-1]}', '--test': f'{crate}::{flags[-1]}'}[flags[0]]


def lane_targets(expression, targets):
    """The `(crate, cargo flags)` of `targets` whose tests the lane filter `expression` can select: for each alternative, the
    binaries it names; every binary of the crates it names by `package`; for `not (...)`, every binary but those its own
    alternatives name alone; for any other alternative, every binary."""
    ids = {binary_id(crate, flags): (crate, flags) for crate, flags in targets}
    chosen = set()
    for alternative in alternatives(expression):
        if alternative.startswith('not'):
            alone = {name for inner in alternatives(alternative[3:]) if (whole := BINARY_ID.fullmatch(inner))
                     for name in [whole[0][len('binary_id(='):-1]]}
            chosen |= {target for name, target in ids.items() if name not in alone}
        elif named := [found[0][len('binary_id(='):-1] for found in BINARY_ID.finditer(alternative)]:
            chosen |= {ids[name] for name in named if name in ids}
        elif crates := set(PACKAGE.findall(alternative)):
            chosen |= {(crate, flags) for crate, flags in targets if crate in crates}
        else:
            chosen |= set(targets)
    return chosen


def can_run(expression, target, file, root):
    """Whether the lane filter `expression` can run a test of `file`, which `target` holds: no only when every alternative
    that selects the target is its `binary_id` and one `test(/regex/)` that matches no `fn` of the file, as `<fn>` or `<file>::<fn>`."""
    names = [name for found in re.findall(r'\bfn\s+(\w+)', source(root / file)) for name in (found, f'{Path(file).stem}::{found}')]
    for alternative in alternatives(expression):
        narrowed = re.fullmatch(r'binary_id\(=[^)]+\) & test\(/([^/]+)/\)', alternative)
        if lane_targets(alternative, [target]) and not (narrowed and names and not any(re.search(narrowed[1], name) for name in names)):
            return True
    return False


def resolved_features(meta):
    """Each workspace crate's features a `cargo nextest run --workspace` enables: every crate's defaults, what its features
    turn on, and what a dependency in use asks of another workspace crate, on any platform. A crate is built both as a
    `member`, with its defaults and its dev-dependencies, and as a dependency, with neither; `name?/feature` brings an unused optional
    dependency in, as it does in Cargo's own resolve."""
    crates, on = {package['name']: package for package in meta['packages']}, set()

    def reached(crate, member):
        features = crates[crate]['features']
        values = [value for feature in features if (crate, member, feature) in on for value in features[feature]]
        asked = [value.partition('/') for value in values]
        if member:
            yield crate, member, 'default'
        for key, slash, _ in asked:
            if not key.endswith('?'):
                yield crate, member, key
            if slash:
                yield crate, member, f'dep:{key.removesuffix("?")}'
        for dep in crates[crate]['dependencies']:
            used = not dep['optional'] or (crate, member, f'dep:{dep["key"]}') in on
            if dep['name'] in crates and used and (member or not dep['dev']):
                wanted = [feature for key, slash, feature in asked if slash and key.removesuffix('?') == dep['key']]
                for feature in (*dep['features'], *wanted, *(['default'] if dep['default'] else [])):
                    yield dep['name'], False, feature

    while more := {fact for crate in crates for member in (True, False) for fact in reached(crate, member)} - on:
        on |= more
    return {crate: {feature for feature in package['features'] if {(crate, True, feature), (crate, False, feature)} & on}
            for crate, package in crates.items()}


def mac(changed, meta, root, features):
    """CI9193a: whether a macOS test, its ping or its libghostty-vt build reaches the diff."""
    return (any(under(path, MAC_READS) for path in changed) or bool(ping(changed, meta, root))
            or lane_args('mac', changed, meta, root, features) is not None)


def testable(meta, root, features):
    """The `(crate, cargo flags, files)` targets `cargo nextest run --workspace` builds: one whose `required-features`
    `features` (each crate's enabled features) lacks builds in no lane."""
    tested = {(package['name'], 'bin' in target['kind'], target['name']) for package in meta['packages']
              for target in package['targets']
              if target.get('test', True) and set(target.get('required-features', [])) <= features.get(package['name'], set())}
    return [(crate, flags, files) for crate, flags, files in test_targets(meta, root)
            if flags == ('--lib',) or (crate, flags[0] == '--bin', flags[-1]) in tested]


def narrowed(chosen, readers, changed, meta, root):
    """The `(crate, cargo flags)` of `chosen` that the changed paths reach (`rust()`; every one when `changed` is None), and
    those of `readers` when a crate's test file changed."""
    reached = 'all' if changed is None else rust(changed, meta, root)
    if reached == 'all':
        return chosen
    lines = [line.split() for line in reached]
    read = any(path.endswith('.rs') and '/tests/' in path for path in changed)
    return {(crate, flags) for crate, flags in chosen if read and (crate, flags) in readers
            or any(line[1] == crate and (len(line) == 2 or tuple(line[2:]) == flags) for line in lines)}


def workspace_args(chosen, targets, meta, root):
    """The `cargo nextest run` arguments that build the `(crate, cargo flags)` of `chosen`, and one integration test of each
    helper crate whose binaries one of them starts (`helpers()`). `--workspace` keeps every lane on one feature set, so each
    restores the dependencies the saved build holds."""
    def command(targets):
        return ['--workspace', *(word for flags in sorted({flags for _, flags in targets}) for word in flags)]

    return ' '.join(command(chosen | anchors(chosen, targets, root) if helpers(command(chosen), meta, root) else chosen))


def lane_args(profile, changed, meta, root, features):
    """L89: the `cargo nextest run` arguments for a CI lane of one nextest profile: the profile's binaries that the changed
    paths reach; None when no binary is reached."""
    targets = testable(meta, root, features)
    expression = tomllib.loads((root / '.config/nextest.toml').read_text())['profile'][profile]['default-filter']
    chosen = lane_targets(expression, [(crate, flags) for crate, flags, _ in targets])
    readers = {target for target, file in TESTS_READERS.items() if target in chosen and can_run(expression, target, file, root)}
    chosen = narrowed(chosen, readers, changed, meta, root)
    return workspace_args(chosen, targets, meta, root) if chosen else None


def packed(seconds, budget):
    """The lanes that run binaries of these seconds, as `(binaries, slices)`: a binary over the budget runs alone, in as many
    slices as hold it; each other one, longest first, joins the first lane with room."""
    lanes = []
    for name in sorted(seconds, key=lambda name: (-seconds[name], name)):
        room = next((lane for lane in lanes if lane['left'] >= seconds[name]), None)
        if seconds[name] <= budget and room:
            room['names'].append(name)
            room['left'] -= seconds[name]
        else:
            lanes.append({'names': [name], 'left': budget - seconds[name]})
    return [(lane['names'], max(1, math.ceil(1 - lane['left'] / budget))) for lane in lanes]


APPLE = re.compile(r'target_vendor = "apple"|target_os = "macos"')


def dependents(name, meta):
    """The workspace crates that depend on the crate `name` on Linux, straight or through another workspace crate."""
    found = {name}
    while more := {package['name'] for package in meta['packages'] if package['name'] not in found
                   and found & {dep['name'] for dep in package['dependencies'] if not APPLE.search(dep['target'] or '')}}:
        found |= more
    return found


def rust_lanes(changed, meta, root, features):
    """CI: the `rust` matrix for the changed paths, or for the whole workspace when `changed` is None: each lane's number,
    the `cargo nextest run` arguments that build its binaries, the filter that runs them alone, its slice of their tests and
    whether the build holds a crate that opens windows or draws on the GPU. Every binary the paths reach is in one lane, or in every slice of one."""
    targets = testable(meta, root, features)
    chosen = narrowed({(crate, flags) for crate, flags, _ in targets}, set(TESTS_READERS), changed, meta, root)
    measured = json.loads((root / RUST_SECONDS).read_text())
    ids = {binary_id(*target): target for target in chosen}
    windows = dependents('tauri', meta) | dependents('gpu-renderer', meta)
    windowed = {flags for crate, flags, _ in targets if crate in windows}
    lanes = [{'args': (args := workspace_args({ids[name] for name in names}, targets, meta, root)),
              'windowed': any(f' {" ".join(flags)} ' in f' {args} ' for flags in windowed),
              'filter': ' | '.join(f'binary_id(={name})' for name in sorted(names)), 'slice': f'{part}/{slices}'}
             for names, slices in packed({name: measured.get(name, 0) + BINARY_S for name in ids}, RUST_LANE_S)
             for part in range(1, slices + 1)]
    return [{'lane': number, **lane} for number, lane in enumerate(lanes, 1)]


@cache
def changed_since(base):
    """The paths changed from where HEAD forked from `base` to the working tree, untracked files included."""
    git = lambda *args: subprocess.run(['git', *args], cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout
    fork = git('merge-base', base, 'HEAD').strip()
    return git('diff', '--name-only', '--no-renames', fork).split() + git('ls-files', '--others', '--exclude-standard').split()


SELECTORS = {'rust': lambda changed: rust(changed, metadata(), ROOT), 'web': web, 'boxd': boxd,
             'ping': lambda changed: ping(changed, metadata(), ROOT), 'first': first, 'spec': spec, 'chromium': chromium,
             'mac': lambda changed: ['true'] * mac(changed, metadata(), ROOT, resolved_features(metadata())), 'web-count': web_count,
             'release': lambda changed: release(changed, metadata(), ROOT)}


def answer(lane, base):
    """What the selector `lane` prints for the diff since `base`."""
    if not base:
        return {'first': '', 'spec': '', 'mac': 'true', 'chromium': '\n'.join(CHROMIUM_PARTS)}.get(lane, 'all')
    changed = changed_since(base)
    selected = SELECTORS[lane](changed)
    if selected != 'all' and lane == 'web':
        selected = sorted(set(selected) | set(app_scans(changed)))
        selected = [str(ROOT / path) for path in selected if (ROOT / path).exists()]
    return '\n'.join(selected) if isinstance(selected, list) else str(selected or '')


CONTRACT_TOOLS = ('tools/contracts/',)
CAPTURES = (APP + 'src/testing/captures.ts',)
INSTALL_READS = re.compile(r'loop/install|install\.sh$|\.github/workflows/check\.yml$')


def flag(value):
    """A GitHub output an `if:` reads as true or empty."""
    return 'true' if value else ''


def plan(base, rust_base):
    """The `plan` job's outputs, name -> value, for a run that tests the diff since `base`, and the Rust
    lanes the one since `rust_base`. The contract tools reach every Rust test, and the captures every web test."""
    changed, rust_changed = (changed_since(since) if since else [] for since in (base, rust_base))
    captures = 'all' if any(path in CAPTURES for path in changed) else ''
    count = captures or answer('web-count', base) or 1
    parts = answer('chromium', base).splitlines()
    meta = metadata()
    lanes = rust_lanes(rust_changed if rust_base else None, meta, ROOT, resolved_features(meta))
    return {'rust': flag(any(under(path, CONTRACT_TOOLS) for path in rust_changed) or answer('rust', rust_base)),
            'rust_lanes': json.dumps(lanes) if lanes else '',
            'mac': answer('mac', rust_base), 'ping': flag(answer('ping', rust_base)), 'release': flag(answer('release', rust_base)),
            'web': flag(captures or answer('web', base)),
            'web_shards': json.dumps(shards(count if count == 'all' else int(count))),
            'chromium': json.dumps(parts, separators=(',', ':')) if parts else '',
            'first': ''.join(f'{path} ' for path in answer('first', base).splitlines()) if base else ' ',
            'install': flag(not base or any(INSTALL_READS.match(path) for path in changed))}


def main(argv):
    if len(argv) == 3 and argv[1] == 'shards':
        print(json.dumps(shards(argv[2] if argv[2] == 'all' else int(argv[2]))))
        return 0
    if len(argv) == 4 and argv[1] == 'plan':
        print('\n'.join(f'{name}={value}' for name, value in plan(argv[2], argv[3]).items()))
        return 0
    if len(argv) == 3 and argv[1] == 'release-reads':
        missed = release_unselected(argv[2])
        for path in missed:
            print(f'::error::rupd reads {path}, which the release selector of loop/affected.py leaves out')
        return int(bool(missed))
    if argv[1:2] == ['rust-helpers']:
        print(' '.join(build_args(helpers(argv[2:], metadata(), ROOT))) or 'skip')
        return 0
    if argv[1:2] == ['rust-contracts']:
        print('fresh' if contracts(argv[2:]) else 'skip')
        return 0
    if argv[1:2] == ['rust-targets'] and len(argv) > 2:
        return rust_targets(argv[2:])
    if argv[1:2] == ['rust-lane'] and len(argv) in (3, 4):
        base = argv[3] if len(argv) == 4 else ''
        meta = metadata()
        if args := lane_args(argv[2], changed_since(base) if base else None, meta, ROOT, resolved_features(meta)):
            print(args)
        return 0
    if len(argv) not in (2, 3) or argv[1] not in SELECTORS:
        print(__doc__, file=sys.stderr)
        return 2
    if selected := answer(argv[1], argv[2] if len(argv) == 3 else ''):
        print(selected)
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
