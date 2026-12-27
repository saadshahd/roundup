"""Folders one run saves in an artifact for later runs. On Linux it is a squashfs image, mounted instead of unpacked: a hosted
runner downloads 5 GB in 21 s, and its disk takes longer than that to write what is in it. macOS mounts no such image without
a kernel extension, so there it is an archive, unpacked while it downloads."""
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


def unpack(archive, folder):
    folder.mkdir(parents=True)
    subprocess.run(['gtar', '-xf', archive, '-I', 'zstd', '-C', folder], check=True)


def overlay(saved, own, path):
    """`path` shows `saved`, and what is written there lands in `own`."""
    written, work = own / 'written', own / 'work'
    for made in (written, work, Path(path)):
        made.mkdir(parents=True, exist_ok=True)
    mount('-t', 'overlay', 'overlay', '-o', f'lowerdir={saved},upperdir={written},workdir={work}', path)


def move(saved, own, path):
    """`path` becomes `saved`."""
    if Path(path).exists():
        shutil.rmtree(path)
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    Path(saved).rename(path)


def squash(image, folders, *extra):
    """An image of the absolute `folders` at their whole paths, and of the files `extra` at its root."""
    # `-no-strip` keeps each folder's whole path, so two folders of one name stay apart.
    subprocess.run(['mksquashfs', *folders, image, '-no-strip', '-comp', 'zstd', '-Xcompression-level', '3', '-b', '256K',
                    '-no-xattrs', '-no-progress', '-quiet'], check=True)
    if extra:  # added to the image just made, so they take its options and land at its root
        subprocess.run(['mksquashfs', *extra, image, '-no-recovery', '-no-progress', '-quiet'], check=True)


def archive(image, folders, *extra):
    """`squash`, as an archive. The `posix` format keeps the parts of a second in a date, which Cargo compares."""
    rooted = [part for path in extra for part in ('-C', path.parent, path.name)]
    subprocess.run(['gtar', '--format=posix', '-I', 'zstd -T0 -3', '-cf', image, *rooted,
                    '-C', '/', *(str(path).lstrip('/') for path in folders)], check=True)


MAC = sys.platform == 'darwin'
SUFFIX, save, open_image, place = ('tar.zst', archive, unpack, move) if MAC else ('sqfs', squash, mount_image, overlay)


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
    """The newest artifact `name`, opened in `folder`, or None, with the reason printed, when none could be had."""
    opened = Path(folder).absolute() / 'image'
    try:
        if not (last := newest(name)):
            print(f'no artifact {name}')
            return None
        # The API answers with a signed address, which takes no `Authorization` header.
        address = subprocess.run(['curl', '-sSf', '--retry', '3', '-o', '/dev/null', '-w', '%{redirect_url}', '-H', '@-', last['archive_download_url']],
                                 check=True, stdout=subprocess.PIPE, text=True, input=f"Authorization: Bearer {os.environ['GH_TOKEN']}").stdout
        if MAC:
            opened.mkdir(parents=True)
            subprocess.run(['bash', '-o', 'pipefail', '-c', 'curl -sSf "$0" | gtar -xf - -I zstd -C "$1"', address, opened], check=True)
        else:
            subprocess.run(['aria2c', '-q', '-x16', '-s16', '-k16M', '--file-allocation=none', '-d', folder, '-o', name, address], check=True)
            mount_image(Path(folder, name), opened)
    except subprocess.CalledProcessError as error:
        print(f'{error.cmd[0]} failed with {error.returncode} for {name}')
        return None
    return opened
