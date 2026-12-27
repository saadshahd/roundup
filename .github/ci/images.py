"""Folders one run saves as a squashfs image in an artifact, and later runs mount instead of unpacking: a hosted runner
downloads 5 GB in 21 s, and its disk takes longer than that to write what is in it."""
from datetime import datetime
import json
import os
from pathlib import Path
import subprocess
import time

from workflow import gh, repository


def mount(*args):
    subprocess.run([*(['sudo'] if os.geteuid() else []), 'mount', *args], check=True)


def mount_image(image, folder):
    folder.mkdir(parents=True)
    mount('-t', 'squashfs', '-o', 'loop,ro', image, folder)


def overlay(lower, own, path):
    """`path` shows `lower`, and what is written there lands in `own`."""
    written, work = own / 'written', own / 'work'
    for made in (written, work, Path(path)):
        made.mkdir(parents=True, exist_ok=True)
    mount('-t', 'overlay', 'overlay', '-o', f'lowerdir={lower},upperdir={written},workdir={work}', path)


def squash(image, folders, *extra):
    """An image of the absolute `folders` at their whole paths, and of the files `extra` at its root."""
    # `-no-strip` keeps each folder's whole path, so two folders of one name stay apart.
    subprocess.run(['mksquashfs', *folders, image, '-no-strip', '-comp', 'zstd', '-Xcompression-level', '3', '-b', '256K',
                    '-no-xattrs', '-no-progress', '-quiet'], check=True)
    if extra:  # added to the image just made, so they take its options and land at its root
        subprocess.run(['mksquashfs', *extra, image, '-no-recovery', '-no-progress', '-quiet'], check=True)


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
    """The path in `folder` of the newest artifact `name`, or None, with the reason printed, when none could be had."""
    try:
        if not (last := newest(name)):
            print(f'no artifact {name}')
            return None
        # The API answers with a signed address, which takes no `Authorization` header.
        address = subprocess.run(['curl', '-sSf', '--retry', '3', '-o', '/dev/null', '-w', '%{redirect_url}', '-H', '@-', last['archive_download_url']],
                                 check=True, stdout=subprocess.PIPE, text=True, input=f"Authorization: Bearer {os.environ['GH_TOKEN']}").stdout
        subprocess.run(['aria2c', '-q', '-x16', '-s16', '-k16M', '--file-allocation=none', '-d', folder, '-o', name, address], check=True)
    except subprocess.CalledProcessError as error:
        print(f'{error.cmd[0]} failed with {error.returncode} for {name}')
        return None
    return Path(folder, name)
