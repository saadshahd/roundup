#!/usr/bin/env python3
"""A `main` build's Cargo state, reused by a later checkout only where every input is the same bytes.

Usage: rust_state.py pack <folder> | rust_state.py restore <folder>

Cargo calls a unit fresh when no input is newer than its output, and a checkout makes every file new. `pack` stores
`$CARGO_TARGET_DIR/debug` without the linked executables, the blob of every file of the commit it was built from, and the
key of what git does not hold. `restore` unpacks it and dates each file whose blob and mode are the same before every
build, and every other file now, so Cargo rebuilds what reads a changed file. A state with another key, or one newer than
this machine's clock, is not unpacked: the build is then cold, never stale."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

OLD = 946684800  # 2000-01-01, before any build
KEYED = ('CARGO_', 'RUSTFLAGS', 'RUSTC', 'GHOSTTY_VT_', 'LIBSQLITE3_', 'CC', 'CFLAGS', 'CXX', 'PKG_CONFIG')
UNKEYED = ('CARGO_HOME', 'CARGO_TERM_COLOR', 'CARGO_REGISTRIES_CRATES_IO_PROTOCOL')


def run(*args):
    return subprocess.run(args, check=True, stdout=subprocess.PIPE, text=True).stdout


def debug():
    return Path(os.environ.get('CARGO_TARGET_DIR', 'target')) / 'debug'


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
    """The linked programs: the tests a lane selects link again, and no other unit reads one."""
    return [path for path in [*folder.glob('*'), *(folder / 'deps').glob('*')]
            if path.is_file() and os.access(path, os.X_OK) and path.suffix != '.so']


def pack(folder):
    if dirty := run('git', 'status', '--porcelain', '--untracked-files=no'):
        raise SystemExit(f'rust-state: the build read files no commit holds:\n{dirty}')
    Path(folder).mkdir(parents=True)
    Path(folder, 'state.json').write_text(json.dumps({'key': key(), 'built': time.time(), 'tree': tree()}))
    with tempfile.NamedTemporaryFile('w') as skipped:
        skipped.write('\n'.join(str(path) for path in executables(debug())))
        skipped.flush()
        subprocess.run(['tar', '-cf', f'{folder}/state.tar.zst', '-I', 'zstd -T0 -3', '--exclude-from', skipped.name, str(debug())],
                       check=True)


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
    shutil.rmtree(debug(), ignore_errors=True)
    subprocess.run(['tar', '-xf', f'{folder}/state.tar.zst', '-I', 'zstd -T0'], check=True)
    date(after, changed)
    print(f'rust-state: {len(changed)} files differ from the commit it was built from')


if __name__ == '__main__':
    {'pack': pack, 'restore': restore}[sys.argv[1]](sys.argv[2])
