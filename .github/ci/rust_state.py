#!/usr/bin/env python3
"""A `main` build's Cargo state, reused by a later checkout only where every input is the same bytes.

Usage: rust_state.py pack <folder> [<build folder under $CARGO_TARGET_DIR>...] | rust_state.py restore <folder>
| rust_state.py fetch <artifact name> <folder>

Cargo calls a unit fresh when no input is newer than its output, and a checkout makes every file new. `pack` stores the
build folders (`debug` when none is named) without the linked executables, the crates Cargo unpacked, the blob of every
file of the commit they were built from, and the key of what git does not hold, which it also writes to `$GITHUB_OUTPUT`
as `key`. `restore` unpacks it, dates each file whose blob and mode are the same before every build, and every other file
now, so Cargo rebuilds what reads a changed file, and leaves a file `restored` in the folder. A state with another key, or
one newer than this machine's clock, is not unpacked: the build is then cold, never stale. `fetch` restores the newest
artifact `<artifact name>-<key>` that `main`, or a dispatched run of this branch, uploaded."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from workflow import gh, repository

OLD = 946684800  # 2000-01-01, before any build
KEYED = ('CARGO_', 'RUSTFLAGS', 'RUSTC', 'LIBSQLITE3_', 'CC', 'CFLAGS', 'CXX', 'PKG_CONFIG')
# Cargo compares its profile, incremental or not, and the variables a build script names, `GHOSTTY_VT_*` and
# `PKG_CONFIG_PATH` among them, itself; `setup-python` sets `PKG_CONFIG_PATH` between a job's `fetch` and its `pack`.
UNKEYED = ('PKG_CONFIG_PATH', 'CARGO_HOME', 'CARGO_INCREMENTAL', 'CARGO_TERM_COLOR', 'CARGO_REGISTRIES_CRATES_IO_PROTOCOL')


def run(*args):
    return subprocess.run(args, check=True, stdout=subprocess.PIPE, text=True).stdout


def target():
    return Path(os.environ.get('CARGO_TARGET_DIR', 'target'))


def cargo_home():
    return Path(os.environ.get('CARGO_HOME', Path.home() / '.cargo'))


def tar(*args):
    # macOS's own `tar` reads `-I` as another option; its runners have GNU tar as `gtar`.
    subprocess.run([shutil.which('gtar') or 'tar', *args], check=True)


def key():
    """What a build reads that no tracked file holds: the compilers, the runner image and the variables Cargo reads."""
    env = {name: value for name, value in os.environ.items() if name.startswith(KEYED) and name not in UNKEYED}
    return hashlib.sha256(json.dumps([run('rustc', '-vV'), run('cc', '--version'), os.environ.get('ImageVersion', ''),
                                      str(Path.cwd()), env], sort_keys=True).encode()).hexdigest()


def tree():
    """Each tracked file of HEAD: its path, mode and blob."""
    files = {}
    for row in run('git', 'ls-tree', '-rz', 'HEAD').split('\0')[:-1]:
        mode, _, blob, path = row.replace('\t', ' ', 1).split(' ', 3)
        files[path] = [mode, blob]
    return files


def executables(folder):
    """The linked programs, and the objects macOS keeps beside them for their line tables: the tests a lane selects link
    again, and no other unit reads one. A `.so` or `.dylib` is a macro crate the compiler loads."""
    return [path for path in [*folder.glob('*'), *(folder / 'deps').glob('*')]
            if path.is_file() and (path.suffix == '.o' or os.access(path, os.X_OK) and path.suffix not in ('.so', '.dylib'))]


def pack(folder, *names):
    if dirty := run('git', 'status', '--porcelain', '--untracked-files=no'):
        raise SystemExit(f'rust-state: the build read files no commit holds:\n{dirty}')
    Path(folder).mkdir(parents=True)
    built = [str(target() / name) for name in names or ['debug']]
    Path(folder, 'state.json').write_text(json.dumps({'key': key(), 'built': time.time(), 'tree': tree(), 'folders': built}))
    with tempfile.NamedTemporaryFile('w') as skipped:
        skipped.write('\n'.join(str(path) for name in built for path in executables(Path(name))))
        skipped.flush()
        crates = [name for name in ('registry', 'git') if (cargo_home() / name).exists()]
        tar('-cf', f'{folder}/state.tar.zst', '-I', 'zstd -T0 -3', '--exclude-from', skipped.name, *built)
        tar('-cf', f'{folder}/crates.tar.zst', '-I', 'zstd -T0 -3', '-C', str(cargo_home()), *crates)
    if 'GITHUB_OUTPUT' in os.environ:
        with open(os.environ['GITHUB_OUTPUT'], 'a') as output:
            output.write(f'key={key()}\n')


def differing(before, after):
    """The paths whose bytes or mode are not the same in both trees, or in the checkout and HEAD, untracked ones included."""
    changed = {path for path in before.keys() | after.keys() if before.get(path) != after.get(path)}
    return changed | {row[3:] for row in run('git', 'status', '--porcelain', '-z', '--no-renames').split('\0') if row}


def date(tracked, changed):
    """Dates the changed files and the folders above them now, and every other tracked file and folder before any build."""
    now = time.time()
    touched = changed | {str(parent) for path in changed for parent in Path(path).parents}
    for path in {*tracked, *(str(parent) for path in tracked for parent in Path(path).parents)}:
        if Path(path).exists():
            stamp = now if path in touched else OLD
            os.utime(path, (stamp, stamp), follow_symlinks=False)


def restore(folder):
    state, after = json.loads(Path(folder, 'state.json').read_text()), tree()
    changed = differing(state['tree'], after)
    # Cargo dates a link by the file it names, so a link that names another file would look old.
    links = [path for path in changed if '120000' in (state['tree'].get(path, [''])[0], after.get(path, [''])[0])]
    if state['key'] != key() or state['built'] >= time.time() or links:
        print('rust-state: another toolchain, image, clock or link: this build starts cold')
        return
    for name in state['folders']:
        shutil.rmtree(name, ignore_errors=True)
    cargo_home().mkdir(exist_ok=True)
    with ThreadPoolExecutor() as pool:
        list(pool.map(lambda args: tar('-xf', *args, '-I', 'zstd -T0'),
                      [[f'{folder}/state.tar.zst'], [f'{folder}/crates.tar.zst', '-C', str(cargo_home())]]))
    date(after, changed)
    Path(folder, 'restored').touch()
    print(f'rust-state: {len(changed)} files differ from the commit it was built from')


def fetch(name, folder):
    """A pull request's run can upload any artifact, so only one of this repository's `main` or of this very branch counts."""
    name = f'{name}-{key()}'
    try:
        found = json.loads(gh('api', f'{repository()}/actions/artifacts?name={name}&per_page=100'))['artifacts']
        trusted = [artifact for artifact in found if not artifact['expired']
                   and artifact['workflow_run']['head_repository_id'] == artifact['workflow_run']['repository_id']
                   and artifact['workflow_run']['head_branch'] in ('main', os.environ['GITHUB_REF_NAME'])]
        newest = max(trusted, key=lambda artifact: artifact['created_at'], default=None)
        if newest:
            gh('run', 'download', str(newest['workflow_run']['id']), '-R', os.environ['GITHUB_REPOSITORY'], '-n', name, '-D', folder)
    except subprocess.CalledProcessError as error:
        newest = None
        print(error)
    if newest:
        restore(folder)
    else:
        print(f'rust-state: no artifact {name}: this build starts cold')


if __name__ == '__main__':
    {'pack': pack, 'restore': restore, 'fetch': fetch}[sys.argv[1]](*sys.argv[2:])
