#!/usr/bin/env python3
"""A `main` build's Cargo state, put under a later checkout and reused only where every input is the same bytes.

Usage: rust_state.py pack <name> <folder> [<build folder under $CARGO_TARGET_DIR>...] | rust_state.py restore <image> <folder>
| rust_state.py fetch <name> <folder> | rust_state.py due <name>

Cargo calls a unit fresh when no input is newer than its output, and a checkout makes every file new. `pack` writes one
image (`images.py`), `<folder>/<name>-<key>.<suffix>`, and its path to `$GITHUB_OUTPUT` as `image`: the build folders (`debug` when none is
named), the crates Cargo unpacked, and the blob of every file of the commit they were built from; the key is what git does
not hold. `restore` opens it, dates each file whose blob and mode are the same before every build, and every other file
now, so Cargo rebuilds what reads a changed file, and leaves a file `restored` in the folder. A state with another key, or one newer than this machine's clock,
is not used: the build is then cold, never stale. `fetch` restores the newest artifact of that name and key that `main`, or
a dispatched run of this branch, uploaded; a push packs none while the newest is under 15 minutes old,
and `due` writes `due=true` to `$GITHUB_OUTPUT` when it would pack one."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

from images import SUFFIX, age, newest, open_image, place, pull, save
from workflow import output

OLD = 946684800
KEYED = ('CARGO_', 'RUSTFLAGS', 'RUSTC', 'LIBSQLITE3_', 'CC', 'CFLAGS', 'CXX', 'PKG_CONFIG')
UNKEYED = ('PKG_CONFIG_PATH', 'CARGO_HOME', 'CARGO_INCREMENTAL', 'CARGO_TERM_COLOR', 'CARGO_REGISTRIES_CRATES_IO_PROTOCOL')


def run(*args):
    return subprocess.run(args, check=True, stdout=subprocess.PIPE, text=True).stdout


def target():
    return Path(os.environ.get('CARGO_TARGET_DIR', 'target'))


def cargo_home():
    return Path(os.environ.get('CARGO_HOME', Path.home() / '.cargo'))


def key():
    """What a build reads that no tracked file holds: the C compiler, the runner image and the variables Cargo reads. The
    Rust compiler is the one `rust-toolchain.toml` pins. Cargo compares the compiler, its profile, incremental or not, and the
    variables a build script names, `GHOSTTY_VT_*` and `PKG_CONFIG_PATH` among them, itself; `setup-python` sets
    `PKG_CONFIG_PATH` between a job's `fetch` and its `pack`."""
    env = {name: value for name, value in os.environ.items() if name.startswith(KEYED) and name not in UNKEYED}
    return hashlib.sha256(json.dumps([Path('rust-toolchain.toml').read_text(), run('cc', '--version'), os.environ.get('ImageVersion', ''),
                                      str(Path.cwd()), env], sort_keys=True).encode()).hexdigest()


def tree():
    """Each tracked file of HEAD: its path, mode and blob."""
    files = {}
    for row in run('git', 'ls-tree', '-rz', 'HEAD').split('\0')[:-1]:
        mode, _, blob, path = row.replace('\t', ' ', 1).split(' ', 3)
        files[path] = [mode, blob]
    return files


def packs(name):
    """Whether this run packs the image `name`."""
    if os.environ.get('GITHUB_EVENT_NAME') == 'push' and (last := newest(name)) and age(last) < 900:
        print(f'rust-state: {name} is under 15 minutes old')
        return False
    return True


def due(name):
    output('due', str(packs(f'{name}-{key()}.{SUFFIX}')).lower())


def pack(name, folder, *built):
    if dirty := run('git', 'status', '--porcelain', '--untracked-files=no'):
        raise SystemExit(f'rust-state: the build read files no commit holds:\n{dirty}')
    image = Path(folder).absolute() / f'{name}-{key()}.{SUFFIX}'
    if not packs(image.name):
        return
    folders = [(target() / path).absolute() for path in built or ['debug']]
    folders += [cargo_home().absolute() / path for path in ('registry', 'git') if (cargo_home() / path).exists()]
    state = image.with_name('state.json')
    image.parent.mkdir(parents=True)
    state.write_text(json.dumps({'key': key(), 'built': time.time(), 'tree': tree(), 'folders': [str(path) for path in folders]}))
    save(image, folders, state)
    output('image', image)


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


def use(opened, folder):
    """Puts the opened state under the checkout, unless a changed link names another file: Cargo dates a link by the file it
    names, so it would look old."""
    state, after = json.loads((opened / 'state.json').read_text()), tree()
    changed = differing(state['tree'], after)
    links = [path for path in changed if '120000' in (state['tree'].get(path, [''])[0], after.get(path, [''])[0])]
    if state['key'] != key() or state['built'] >= time.time() or links:
        print('rust-state: another toolchain, image, clock or link: this build starts cold')
        return
    for number, path in enumerate(state['folders']):
        place(f'{opened}{path}', folder / str(number), path)
    date(after, changed)
    (folder / 'restored').touch()
    print(f'rust-state: {len(changed)} files differ from the commit it was built from')


def restore(image, folder):
    folder = Path(folder).absolute()
    open_image(image, folder / 'image')
    use(folder / 'image', folder)


def fetch(name, folder):
    if opened := pull(f'{name}-{key()}.{SUFFIX}', folder):
        use(opened, Path(folder).absolute())
    else:
        print('rust-state: this build starts cold')


if __name__ == '__main__':
    {'due': due, 'pack': pack, 'restore': restore, 'fetch': fetch}[sys.argv[1]](*sys.argv[2:])
