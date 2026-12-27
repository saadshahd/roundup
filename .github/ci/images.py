"""Folders one run saves in an artifact for later runs. On Linux it is a squashfs image, mounted instead of unpacked: a hosted
runner downloads 5 GB in 21 s, and its disk takes longer than that to write what is in it. macOS mounts a disk image instead,
and `-shadow` keeps what a build writes beside it."""
from datetime import datetime
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

from workflow import gh, repository


def mount(*args):
    subprocess.run([*(['sudo'] if os.geteuid() else []), 'mount', *args], check=True)


def mount_image(image, folder):
    folder.mkdir(parents=True)
    mount('-t', 'squashfs', '-o', 'loop,ro', image, folder)


def attach(image, folder):
    folder.mkdir(parents=True)
    subprocess.run(['hdiutil', 'attach', image, '-shadow', f'{image}.shadow', '-mountpoint', folder, '-noverify', '-nobrowse', '-owners', 'on',
                    '-quiet'], check=True)


def overlay(saved, own, path):
    """`path` shows `saved`, and what is written there lands in `own`."""
    written, work = own / 'written', own / 'work'
    for made in (written, work, Path(path)):
        made.mkdir(parents=True, exist_ok=True)
    mount('-t', 'overlay', 'overlay', '-o', f'lowerdir={saved},upperdir={written},workdir={work}', path)


def link(saved, own, path):
    """`path` names `saved`: macOS has no bind mount."""
    if Path(path).is_symlink():
        Path(path).unlink()
    elif Path(path).exists():
        shutil.rmtree(path)
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    Path(path).symlink_to(saved)


def squash(image, folders, *extra):
    """An image of the absolute `folders` at their whole paths (`-no-strip`, so two folders of one name stay apart), and of
    the files `extra`, which a second call adds at its root."""
    subprocess.run(['mksquashfs', *folders, image, '-no-strip', '-comp', 'zstd', '-Xcompression-level', '3', '-b', '256K',
                    '-no-xattrs', '-no-progress', '-quiet'], check=True)
    if extra:
        subprocess.run(['mksquashfs', *extra, image, '-no-recovery', '-no-progress', '-quiet'], check=True)


def disk_image(image, folders, *extra):
    """`squash`, as a macOS disk image of copy-on-write copies. APFS keeps the parts of a second in a date, which Cargo compares."""
    root = Path(image).with_name('root')
    for path in folders:
        made = Path(f'{root}{path}')
        made.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(['/bin/cp', '-cRHp', path, made], check=True)
    for path in extra:
        shutil.copy2(path, root)
    subprocess.run(['hdiutil', 'create', '-srcfolder', root, '-fs', 'APFS', '-format', 'ULFO', '-volname', 'saved', '-quiet', image], check=True)
    shutil.rmtree(root)


MAC = sys.platform == 'darwin'
SUFFIX, save, open_image, place = ('dmg', disk_image, attach, link) if MAC else ('sqfs', squash, mount_image, overlay)


def newest(name):
    """A pull request's run can upload any artifact, so only one of this repository's `main` or of this very branch counts."""
    found = json.loads(gh('api', f'{repository()}/actions/artifacts?name={name}&per_page=100'))['artifacts']
    trusted = [artifact for artifact in found if not artifact['expired']
               and artifact['workflow_run']['head_repository_id'] == artifact['workflow_run']['repository_id']
               and artifact['workflow_run']['head_branch'] in ('main', os.environ['GITHUB_REF_NAME'])]
    return max(trusted, key=lambda artifact: artifact['created_at'], default=None)


def age(artifact):
    return time.time() - datetime.fromisoformat(artifact['created_at']).timestamp()


def pull(name, folder):
    """The newest artifact `name`, opened in `folder`, or None, with the reason printed, when none could be had. The API
    answers with a signed address, which takes no `Authorization` header."""
    opened, began = Path(folder).absolute() / 'image', time.monotonic()
    try:
        if not (last := newest(name)):
            print(f'no artifact {name}')
            return None
        address = subprocess.run(['curl', '-sSf', '--retry', '3', '-o', '/dev/null', '-w', '%{redirect_url}', '-H', '@-', last['archive_download_url']],
                                 check=True, stdout=subprocess.PIPE, text=True, input=f"Authorization: Bearer {os.environ['GH_TOKEN']}").stdout
        if not shutil.which('aria2c'):
            subprocess.run(['brew', 'install', '-q', 'aria2'], check=True, env={**os.environ, 'HOMEBREW_NO_AUTO_UPDATE': '1', 'HOMEBREW_NO_INSTALL_CLEANUP': '1'})
        subprocess.run(['aria2c', '-q', '-x16', '-s16', '-k16M', '--file-allocation=none', '-d', folder, '-o', name, address], check=True)
        print(f'{name}: downloaded at {time.monotonic() - began:.0f} s')
        open_image(Path(folder, name), opened)
    except subprocess.CalledProcessError as error:
        print(f'{error.cmd[0]} failed with {error.returncode} for {name}')
        return None
    return opened
