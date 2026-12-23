# Why `check` judges red tests as it does

Status: Accepted

## Decision

Each line is a choice in `.github/ci/` that the code cannot explain by itself (CI12056a to CI12056c).

### Red tests of `main`

- A lane counts a failure as a test failure only when the runner's exit status says so: 100 from nextest, 1 from vitest. `loop/app-data.py` answers 125 when a failed command also wrote App data, so that write is never read as a red test.
- A test that timed out or crashed is no test failure, even when it is on the list: the list holds names, not reasons.
- The list is kept per suite, because one test name can fail on macOS and pass on Linux.
- A list names the suites whose lanes ended with no complete report as `unlisted`. A PR still reads it, since a short list only fails more. The search for a breaking PR skips it, since a test missing there may have been red.
- Only lists from `main` in this repository count: any branch can upload an artifact under the same name.
- Extension tests write no test report, so a red one fails a PR even when it is red on `main`.

### Clean merges

- The merge is redone against the one fork commit GitHub names, so `plan` fetches four commits and not the history. With several fork commits the trees differ and the lanes run.
- Only the direct parent's result is kept. A kept result is itself green, so a chain of clean merges carries it.

### The breaking PR

- The earlier commit is tried here too before a PR is named. A test that needs something this job lacks fails there as well, and blames nobody.
- The job runs inside `main`'s `check` run, so the next `main` run waits for it. Its limit is 30 minutes.

### Scripts moved out of `check.yml`

- `check.yml` stood 2 lines under its 1000-line ceiling, so its longest scripts now live in `.github/ci/`.
- `migrations.sh` runs the guard and the recorded exceptions of the base commit, so a PR cannot widen its own exceptions.
