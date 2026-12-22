import json
import os
import subprocess
import sys

from workflow import gh, git, repository, summarize


def tree_and_parents(commit):
    header = git('cat-file', 'commit', commit).split('\n\n', 1)[0].splitlines()
    fields = [line.split(' ', 1) for line in header if line.startswith(('tree ', 'parent '))]
    return fields[0][1], [value for name, value in fields if name == 'parent']


def on_main(commit):
    return gh('api', f'{repository()}/compare/{commit}...main?per_page=1', '--jq', '.status').strip() in ('ahead', 'identical')


def was_green(commit):
    lines = gh('api', '--paginate', f'{repository()}/commits/{commit}/check-runs?check_name=check&filter=all&per_page=100', '--jq',
               '.check_runs[] | select(.app.slug == "github-actions" and .conclusion != "neutral") | {id, conclusion}').splitlines()
    runs = [json.loads(line) for line in lines]
    return bool(runs) and max(runs, key=lambda run: run['id'])['conclusion'] == 'success'


def merges_clean(tree, branch, merged):
    fork = gh('api', f'{repository()}/compare/{merged}...{branch}?per_page=1', '--jq', '.merge_base_commit.sha').strip()
    git('fetch', '--quiet', '--no-tags', '--depth=1', 'origin', fork, branch, merged)
    result = subprocess.run(['git', 'merge-tree', '--write-tree', '--no-messages', f'--merge-base={fork}', branch, merged],
                            stdout=subprocess.PIPE, text=True)
    return result.returncode == 0 and result.stdout.strip() == tree


def kept(head):
    tree, parents = tree_and_parents(head)
    if len(parents) != 2:
        return None
    branch, merged = parents
    return branch if on_main(merged) and was_green(branch) and merges_clean(tree, branch, merged) else None


def main():
    try:
        green = kept(os.environ['HEAD_SHA'])
    except (OSError, subprocess.CalledProcessError, ValueError, KeyError) as error:
        print(f'::warning::the lanes run: the earlier result could not be read: {error!r}')
        return 0
    if green:
        with open(os.environ['GITHUB_OUTPUT'], 'a') as output:
            output.write(f'green={green}\n')
        summarize('No lane runs', [f'this head only merges main, cleanly, into {green}, whose `check` was green'])
    return 0


if __name__ == '__main__':
    sys.exit(main())
