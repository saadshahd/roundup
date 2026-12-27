import os
import subprocess


def gh(*args):
    return subprocess.run(['gh', *args], check=True, stdout=subprocess.PIPE, text=True).stdout


def git(*args):
    return subprocess.run(['git', *args], check=True, stdout=subprocess.PIPE, text=True).stdout


def repository():
    return 'repos/' + os.environ['GITHUB_REPOSITORY']


def summarize(title, rows):
    text = f'### {title}\n\n' + ''.join(f'- {row}\n' for row in rows) + '\n'
    print(text, flush=True)
    if 'GITHUB_STEP_SUMMARY' in os.environ:
        with open(os.environ['GITHUB_STEP_SUMMARY'], 'a') as summary:
            summary.write(text)


def output(name, value):
    if 'GITHUB_OUTPUT' in os.environ:
        with open(os.environ['GITHUB_OUTPUT'], 'a') as file:
            file.write(f'{name}={value}\n')
