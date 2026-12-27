#!/usr/bin/env python3
"""A `main` build's Cargo state, mounted under a later checkout and reused only where every input is the same bytes.

Usage: rust_state.py pack <name> <folder> [<build folder under $CARGO_TARGET_DIR>...] | rust_state.py restore <image> <folder>
| rust_state.py fetch <name> <folder>

Cargo calls a unit fresh when no input is newer than its output, and a checkout makes every file new. `pack` writes one
image, `<folder>/<name>-<key>.sqfs`, and its path to `$GITHUB_OUTPUT` as `image`: the build folders (`debug` when none is
named), the crates Cargo unpacked, and the blob of every file of the commit they were built from; the key is what git does
not hold. `restore` mounts it, dates each file whose blob and mode are the same before every build, and every other file
now, so Cargo rebuilds what reads a changed file, and leaves a file `restored` in the folder. Nothing is unpacked: a build
reads what it needs from the image and writes beside it. A state with another key, or one newer than this machine's clock,
is not used: the build is then cold, never stale. `fetch` restores the newest artifact of that name and key that `main`, or
a dispatched run of this branch, uploaded; a push packs none while the newest is under an hour old."""
from datetime import datetime
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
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


def mount(*args):
    subprocess.run([*(['sudo'] if os.geteuid() else []), 'mount', *args], check=True)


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


def newest(name):
    """A pull request's run can upload any artifact, so only one of this repository's `main` or of this very branch counts."""
    found = json.loads(gh('api', f'{repository()}/actions/artifacts?name={name}&per_page=100'))['artifacts']
    trusted = [artifact for artifact in found if not artifact['expired']
               and artifact['workflow_run']['head_repository_id'] == artifact['workflow_run']['repository_id']
               and artifact['workflow_run']['head_branch'] in ('main', os.environ['GITHUB_REF_NAME'])]
    return max(trusted, key=lambda artifact: artifact['created_at'], default=None)


def pack(name, folder, *built):
    if dirty := run('git', 'status', '--porcelain', '--untracked-files=no'):
        raise SystemExit(f'rust-state: the build read files no commit holds:\n{dirty}')
    image = Path(folder).absolute() / f'{name}-{key()}.sqfs'
    if os.environ.get('GITHUB_EVENT_NAME') == 'push' and (last := newest(image.name)):
        if time.time() - datetime.fromisoformat(last['created_at']).timestamp() < 3600:
            print(f'rust-state: {image.name} is under an hour old')
            return
    folders = [(target() / path).absolute() for path in built or ['debug']]
    folders += [cargo_home().absolute() / path for path in ('registry', 'git') if (cargo_home() / path).exists()]
    state = image.with_name('state.json')
    image.parent.mkdir(parents=True)
    state.write_text(json.dumps({'key': key(), 'built': time.time(), 'tree': tree(), 'folders': [str(path) for path in folders]}))
    # `-no-strip` keeps each folder's whole path, so two folders of one name stay apart.
    subprocess.run(['mksquashfs', *folders, image, '-no-strip', '-comp', 'zstd', '-Xcompression-level', '3', '-b', '256K',
                    '-no-xattrs', '-no-progress', '-quiet'], check=True)
    # Added to the image just made, so it takes that image's options and lands at its root.
    subprocess.run(['mksquashfs', state, image, '-no-recovery', '-no-progress', '-quiet'], check=True)
    if 'GITHUB_OUTPUT' in os.environ:
        with open(os.environ['GITHUB_OUTPUT'], 'a') as output:
            output.write(f'image={image}\n')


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


def restore(image, folder):
    folder = Path(folder).absolute()
    lower = folder / 'image'
    lower.mkdir(parents=True)
    mount('-t', 'squashfs', '-o', 'loop,ro', image, lower)
    state, after = json.loads((lower / 'state.json').read_text()), tree()
    changed = differing(state['tree'], after)
    # Cargo dates a link by the file it names, so a link that names another file would look old.
    links = [path for path in changed if '120000' in (state['tree'].get(path, [''])[0], after.get(path, [''])[0])]
    if state['key'] != key() or state['built'] >= time.time() or links:
        print('rust-state: another toolchain, image, clock or link: this build starts cold')
        return
    for number, path in enumerate(state['folders']):
        written, work = folder / f'{number}/written', folder / f'{number}/work'
        for made in (written, work, Path(path)):
            made.mkdir(parents=True, exist_ok=True)
        mount('-t', 'overlay', 'overlay', '-o', f'lowerdir={lower}{path},upperdir={written},workdir={work}', path)
    date(after, changed)
    (folder / 'restored').touch()
    print(f'rust-state: {len(changed)} files differ from the commit it was built from')


def fetch(name, folder):
    name = f'{name}-{key()}.sqfs'
    try:
        if not (last := newest(name)):
            print(f'rust-state: no artifact {name}: this build starts cold')
            return
        # The API answers with a signed address, which takes no `Authorization` header.
        address = subprocess.run(['curl', '-sSf', '--retry', '3', '-o', '/dev/null', '-w', '%{redirect_url}', '-H', '@-', last['archive_download_url']],
                                 check=True, stdout=subprocess.PIPE, text=True, input=f"Authorization: Bearer {os.environ['GH_TOKEN']}").stdout
        subprocess.run(['aria2c', '-q', '-x16', '-s16', '-k16M', '--file-allocation=none', '-d', folder, '-o', name, address], check=True)
    except subprocess.CalledProcessError as error:
        print(f'rust-state: {error.cmd[0]} failed with {error.returncode}: this build starts cold')
        return
    restore(Path(folder, name), folder)


if __name__ == '__main__':
    {'pack': pack, 'restore': restore, 'fetch': fetch}[sys.argv[1]](*sys.argv[2:])
