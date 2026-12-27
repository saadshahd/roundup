# E14 full-run observer

`observe.py run` runs one **complete** Linux CI test lane. It keeps the existing
five nextest profiles, four Rust test threads, nine Vitest shards, package tests,
contract freshness check, Chromium fault observer (`--fault-log`, hosted lanes only) and all configured reporters.
The temporary nextest configuration copies the checkout's entire configuration
and adds JUnit output plus a Nextest run-wrapper for precise timestamps. The temporary web configuration adds one reporter.
No dependency pin, group, filter or scheduler changes.

```text
full lane command
  ├── nextest execution wrapper + JUnit / Vitest worker diagnostics → lifecycle.json
  ├── psutil whole-runner samples             → memory.jsonl
  └── commit, cache state, runner, command     → lane.json
baseline + head (all 12 lanes each)            → compare → report
```

Use a dedicated Linux runner with the same setup as `check.yml` (including its
native packages, headless browser, pinned Node/Rust/Claude/aimock and restored
caches). Never run lanes concurrently on one runner: the runner is the memory
boundary. The observer records whole-machine `total - available` physical memory,
including every simultaneous test child and runner services, **not** maximum
per-process RSS or a sum of child high-water marks. `memory.jsonl` retains the
50 ms samples. The reported peak is the largest observed sample; it is not a
claim of an unsampled kernel high-water mark. A late sample is a stalled runner, not missing evidence: the largest gap is reported as `max_sample_gap_ms` and never fails the lane. Unordered or non-finite timestamps and incomplete lane coverage still fail.
In CI the memory collector starts before the setup action and runs through test
completion, so compilation, dependency installation, cache restoration, browser
warmup and test hooks are covered too. Actions job API timestamps provide full
lane elapsed time; command elapsed time is also retained. Local `run` commands
without `--memory-log` measure the test command interval only. For full-lane
local measurements, start `observe.py memory --output /tmp/e14-memory.jsonl`
before setup, then give that path to `run --memory-log`; the supervisor stops
and joins the collector after the lane command. The collector times out and
fails after 40 minutes, past the 35-minute job limit, rather than surviving a run indefinitely.

For a baseline that predates this helper, retain this directory outside both
checkouts, and invoke its absolute path with each checkout as the working
directory. Use the **same observer revision** on both sides. Install its dependency
once with the Python interpreter used for the commands:

```sh
python3 -m pip install -r /tmp/e14-observer/requirements.txt
cd /path/to/checkout-at-the-exact-baseline-or-head-commit
python3 /tmp/e14-observer/observe.py run --lane rust1 \
  --output /tmp/e14/baseline/rust1 --cache-state 'cold: fresh runner, no restored target or pnpm cache'
```

Run `rust1` through `rust5` and `web1` through `web31`, each on an equivalently
prepared runner, writing `/tmp/e14/baseline/<lane>`. Repeat on head into
`/tmp/e14/head/<lane>`. Replace the example cache description with the actual
preparation or restore hits/misses and keys. Warm and cold measurements are not
interchangeable. Preserve the raw files and command logs from **every** lane.
Fresh output directories are mandatory; an earlier passing observation cannot
survive a failed rerun.

In `check.yml`, each lane uploads `e14-<lane>-<attempt>` even on failure. Main and
workflow-dispatch runs select the full suite. PR runs preserve `$BASE` selection,
record `full: false` and cannot satisfy E14. Artifact directories merge into the
same baseline/head layout. Download full setup logs as cache restore provenance:

```sh
gh run download BASELINE_RUN --pattern 'e14-*' --dir /tmp/e14/baseline-artifacts
gh run download HEAD_RUN --pattern 'e14-*' --dir /tmp/e14/head-artifacts
# Copy each downloaded <artifact>/<lane> directory into baseline/<lane> or head/<lane>.
gh run view BASELINE_RUN --log > /tmp/e14/baseline.log
gh run view HEAD_RUN --log > /tmp/e14/head.log
gh api 'repos/saadshahd/roundup/actions/runs/BASELINE_RUN/jobs?per_page=100' > /tmp/e14/baseline-jobs.json
gh api 'repos/saadshahd/roundup/actions/runs/HEAD_RUN/jobs?per_page=100' > /tmp/e14/head-jobs.json
python3 /tmp/e14-observer/observe.py compare /tmp/e14/baseline /tmp/e14/head \
  --baseline-log /tmp/e14/baseline.log --head-log /tmp/e14/head.log \
  --baseline-jobs /tmp/e14/baseline-jobs.json --head-jobs /tmp/e14/head-jobs.json > /tmp/e14/report.md
```

CI comparisons require setup log entries with cache outcomes and successful
job timings matching the measured run and commit for every lane;
those exact entries accompany the commands and runner identity in the report.
Check the recorded restore keys and hit/miss outcomes for equivalent cache
preparation; a generic CI description alone is not evidence of a warm hit.
Local runs require an explicit cache preparation description instead.

A failed command returns its failure status and preserves raw reports. Missing
reports, missing timestamps, incomplete memory coverage, retries, failed tests,
partial selections, missing lanes, mixed commits, non-equivalent runner images,
or a fifth overlapping real-Claude test fail visibly. The Nextest wrapper brackets the unchanged test command with wall-clock
timestamps; JUnit verifies its result and complete test identity set. Missing,
failed or duplicate wrapper records fail. JUnit rounds timestamps and durations
to milliseconds and can falsely report a fifth overlapping test at a handoff;
no tolerance is subtracted from actual overlaps. Wrapper intervals and Vitest's public worker diagnostics define half-open
intervals; an end and a start at the same time do not overlap. All tests in the
real-Claude Rust binaries (including **B21**) are conservatively counted; web
files referencing model fixtures or `realModel` are counted. Skipped tests have
no execution interval. Hooks before/after tests are not test intervals. The
raw JUnit/web reports retain unsuccessful results even when normalization fails.

Do not call an old successful `check` log a baseline memory observation: the
baseline must be **rerun** with this observer. A report with fewer than 24
complete lanes is rejected. The final #1844 PR needs that measured report;
observer regression fixtures alone do not establish the full-run observation.

```sh
python3 tools/e14/observe.test.py
```

These boundary tests exercise a real Nextest JUnit report and a real failing
Vitest run, reject an intentionally overlapping fifth test, and reject failed
lanes and absent/incomplete evidence. They are not benchmark measurements.

## Reuse

- **Selected:** nextest's [JUnit reporter](https://nexte.st/docs/machine-readable/junit/),
  maintained in [0.9.148, 2026-10-07](https://github.com/nextest-rs/nextest/releases/tag/cargo-nextest-0.9.148),
  supplies complete test identities and results. Its millisecond precision is
  insufficient for exact overlap at handoffs. The same maintained release
  supports [run-wrapper scripts](https://nexte.st/docs/configuration/wrapper-scripts/),
  selected to record precise intervals around the unchanged command. The
  libtest JSON alternative has no per-test wall-clock timestamp contract; its
  buffered events cannot supply execution timestamps. No custom scheduler is added.
- **Selected:** Vitest's [public diagnostics](https://vitest.dev/api/advanced/test-case.html#diagnostic),
  maintained in [5.0.3, 2026-09-30](https://github.com/vitest-dev/vitest/releases/tag/v5.0.3),
  supplies per-test start and duration. Its built-in JSON reporter exports only
  file-level start/end times, so it cannot prove per-test overlap. The small
  reporter template adapts the public API without inventing runner scheduling.
- **Selected:** [psutil](https://github.com/giampaolo/psutil),
  [7.2.2, 2026-01-28](https://github.com/giampaolo/psutil/blob/master/docs/changelog.rst),
  provides aggregate physical memory measurements. No process walker or memory
  parser is added. Neither nextest nor Vitest measures whole-runner physical
  memory or combines both runners' evidence, so the helper only orchestrates
  these existing tools and validates their results.

The Rust tests counted for real-Claude concurrency are those in nextest's `real-claude`
group: the run wrapper records the group nextest gives each test, and `start_real` fails a
test that starts a real `claude` outside it. `required_test_prefix` in `rust-suites.json`
requires B21 evidence; it is a report reference, not a launch site. The observer runs test lanes through
`loop/app-data.py`, which owns their app-data isolation and cleanup. The manifest
is included in the observer revision hashes so comparisons cannot mix classifications.

## CI3781 opt-in compilation/link observation

On **hosted Linux only**, add `--build-observation` to the existing Rust `run`
command in an experiment's permitted `check.yml` settings. Use empty `BASE`;
the command rejects selected PR runs, web lanes, local and self-hosted runners.
Do not change tests, nextest profiles, four threads, release settings or the
selected linker. Ordinary invocations install no proxy and collect no build trace.

```sh
python3 tools/e14/observe.py run --lane rust1 --base '' \
  --build-observation --memory-log "$RUNNER_TEMP/e14-memory.jsonl" \
  --output "$RUNNER_TEMP/e14/rust1" --cache-state 'actual cache preparation and keys'
```

Repeat for rust2–rust5. Setup's earlier `rupd` build is outside this command:
retain its Actions logs separately; do not add it to the measured lane's build
interval or call it cache transfer time. A restored/previously compiled unit is
not a new compilation sample. For cold package ranking, prepare the empty-cache
state CI3781 requires before setup and disclose any setup compilation. An empty
or fully warm command with no unit/link evidence is invalid for link measurement.

```text
unchanged just test-rust-since '' --profile ciN --test-threads 4
  cargo build              → --timings + strace (build only)
  cargo nextest run         → --timings → Cargo test --no-run + strace
    original tests         → existing E14 wrapper/JUnit, outside strace
  contracts-fresh          → original Cargo run + --timings + strace
```

The run-owned Cargo proxy is an immutable copy of the collector, so later checkout
edits cannot change an in-flight observation. It dispatches the installed nextest executable directly
so its `CARGO` points back to the proxy for compilation. It forwards all other
arguments and the existing environment, wrappers, target directory and linker
settings. It never substitutes another build, compiler, linker or scheduler.
Cargo timing files are copied immediately after each invocation, independently
of other invocations' reports. Existing test skip/failure/retry records, memory
sampling, app-data cleanup and exit behavior remain active.

Each `build/cargo-*/` directory retains:

| File | Evidence |
| --- | --- |
| `cargo-timing-*.html` | Raw Cargo unit durations, targets, features, profile, build start and duration |
| `trace.<pid>` | strace exec arguments, descendants, exec errors, signals and real exits; argv bytes use `-xx` hex encoding |
| `strace.stderr` | Cargo diagnostics and tracer errors |
| `cargo.stdout` | Raw Cargo JSON compiler-artifact, build-script and build-finished records; program output for Cargo run |
| `build.json` | Original/effective commands, command envelope, successful exec intervals and failed exec attempts, collection status |

`build/summary.json` validates the raw records, retains units/profile/features,
verifies newly compiled executables/shared libraries have matching link outputs,
and ranks **all packages by descending summed unit wall seconds** across the
lane's actual Cargo invocations (package name/version, stable lexical tie break).
Take its first three `packages` rows for #3985's llvm-lines work. Summed unit
seconds overlap and are neither elapsed build time nor link time. The raw HTML
format is Cargo-version-specific; unsupported reports fail rather than yielding
an invented ranking.

`cargo_interval` uses raw successful Cargo CLI exec and process exit records for
`build` and `test --no-run`. For `cargo run`, it ends at the requested program's
successful exec after Cargo's retained `build-finished` success, before that
program executes. These intervals include Cargo finalization/launch overhead.
`cargo_reports` separately retains Cargo's internal build start and rounded
chart duration; that rounded duration is never used to invent an end timestamp.
`build.json`'s `start`/`end` bracket the whole command, including tracer
startup/shutdown and, for `cargo run`, the requested program's execution. Link records bracket
successful `execve` to process exit in seconds since the Unix epoch; compiler
drivers and the actual child linker are both retained, identified by executable,
`-o` output and the owning Cargo profile. Do not sum nested driver/linker
intervals. Raw traces also retain rustc's effective per-target flags. PATH-search
exec failures are kept separately with the real errno, not mistaken for a
successful linker start. A failed linker process retains its real exit/signal
and invalidates the observation. An incomplete interval, truncated/unsupported
record, missing report or unretained `@response` file also invalidates it; never
replace missing measurements with zero. Investigate and repair an unsupported
invocation before using it in a comparison.

The observer adds Python proxy startup, Cargo HTML generation, ptrace process
tracing, trace writes, stdout retention/replay and report copying. This overhead is **not calibrated or
subtracted**. Exec timestamps include loader startup and tracing overhead; they
are observed process intervals, not CPU time. Use this exact observer revision
on instrumented baseline and candidate, and retain the overhead in command/job
measurements. Do not compare an instrumented candidate with an uninstrumented
baseline. This support supplies no speedup claim.

A build timeout (15 minutes, not a larger lane allowance) or termination kills
only that proxy's new process group, waits up to five seconds, then escalates
to SIGKILL and waits again. Raw evidence remains in place; incomplete collection
or unsuccessful cleanup cannot validate. Output directories must be fresh and
remain outside the checkout. Do not delete shared caches or kill other runs.

`build/facts.json` retains CPU model/count/topology from `lscpu --json`, toolchain,
Cargo/nextest/strace versions and Cargo metadata. `settings.json` retains relevant
compiler/profile/linker environment settings and configuration hashes; raw rustc
and linker exec records retain the effective arguments. `lane.json` retains
architecture, CPU model/count, OS/image, memory, source commit, observer content
hashes, exact lane command, lock hashes and Actions run identity. Use the same
observer files on both experiment sides, even when measuring older checkouts.

Download E14 artifacts and Actions logs/jobs JSON using the commands above.
Match source SHA, run id/attempt and lane job URL before combining evidence:
Actions job start/end supplies full hosted-lane time; setup/cache logs supply
lookup/miss or download/unpack boundaries, keys, hit/miss and bytes. A whole
setup-action duration includes installation and other work and is not a pure
restore interval. A Builder demonstration's command duration is not the full
`check` lane or an adoption baseline. Preserve every failed/timeout/skipped
sample and code alongside successes. #3985 owns matching cache states, the
three-sample medians/ranges, candidate decisions and llvm-lines table.

### Collection reuse

Cargo 1.99.0's installed `--timings` and nextest 0.9.149's forwarding flag were
probed with a real compilation. [Cargo timings](https://doc.rust-lang.org/cargo/reference/timings.html)
supply unit reports. Cargo’s [JSON compiler-artifact/build-finished messages](https://doc.rust-lang.org/cargo/reference/external-tools.html) supply target/profile/features and completion status, but no external linker argv or process exit interval.
Existing E14 artifacts and Actions logs supply lifecycle, runner memory, job
and cache facts; they do not contain linker intervals.

- **Selected:** [strace](https://strace.io/), already installed by the hosted E12
  lane; maintained [v7.3, 2026-10-22](https://github.com/strace/strace/releases/tag/v7.3).
  Its process tracer supplies actual exec/exit records without replacing the
  linker. The observer adapts those records and Cargo's reports; it implements
  no tracer or profiling service. The installed 6.8 is retained in facts.
- **Rejected:** [BCC v0.37.0, 2026-07-02](https://github.com/iovisor/bcc/releases/tag/v0.37.0).
  `execsnoop` limits captured arguments and lacks paired process exit status;
  it cannot supply complete argv/intervals and needs privileged kernel tracing.
- **Rejected:** [measureme 12.0.3, 2025-07-08](https://github.com/rust-lang/measureme/releases/tag/12.0.3).
  rustc self-profiling requires compiler instrumentation and does not supply
  external linker argv/status. Cargo's stable reports already cover unit timing.

Behavioral collection tests run with the existing `observe.test.py` command.
They compile a tiny fixture through real nextest, retain a real failed linker,
terminate a run-owned build descendant, and reject absent/incomplete raw reports
and intervals. The source-text timeout
configuration test was removed under rule 10; the existing memory stop/coverage
observers still prove collector completion and whole-lane coverage. The
40-minute collector bound and all existing budgets remain unchanged.

### Hosted capability demonstration (2026-10-25)

[Run 40179342510](https://github.com/saadshahd/roundup/actions/runs/40179342510),
[job 121127217065](https://github.com/saadshahd/roundup/actions/runs/40179342510/job/121127217065),
measured source [e6b4a0ff5ea62b05a51cd085c17e63c4ac29ed08](https://github.com/saadshahd/roundup/commit/e6b4a0ff5ea62b05a51cd085c17e63c4ac29ed08):
`rust1`, empty BASE, profile `ci1`, four threads, exit 0, 310 tests passing.
The command took 376.497 seconds; this is **not full hosted check-job time**.
The Builder workflow's own head differs from its measured checkout; both SHAs
are retained in the evidence. The runner was a 4-vCPU x86_64 AMD EPYC 7763,
Ubuntu image `20261023.334.3`.

The final sample retains three Cargo timing reports, 175 compiled units and
608 driver/linker exec intervals for 152 output paths. Its observed chain is
`cc → collect2 → ld.lld → rust-lld`, not an assumed GNU ld baseline.
All selected linker processes exited successfully. Original test/profile/release
settings and E14's memory/concurrency validation passed.

| Package | Summed unit wall seconds (demonstration only) |
| --- | ---: |
| rup@0.0.0 | 319.54 |
| rupd@0.0.0 | 179.02 |
| agents@0.0.0 | 134.76 |

This was a capability observation with warm run-owned dependency outputs after
lints and main merges. No cache was deleted. These overlapping unit sums are
not link or elapsed build time, and this ranking does not replace #3985's cold
compilation selection. No candidate or gain is evaluated here.

The run's existing `answer-3995` artifact contains
`ci3781/hosted-rust1-observation.tar.gz`, with `rust1-final/`, its complete log
and exit code, and the exact observer sources in `collector-final/`.
`preliminary-observation.tar.gz` retains the earlier 309-test sample, original
raw files/reports and its separately identified final revalidation; its source,
cache preparation and collector revision differ, so do not compare the samples.

```sh
gh run download 40179342510 --name answer-3995 --dir /tmp/ci3781-artifact
mkdir -p /tmp/ci3781-raw
tar -xzf /tmp/ci3781-artifact/ci3781/hosted-rust1-observation.tar.gz -C /tmp/ci3781-raw
```

Read `rust1-final/build/summary.json`, `lane.json`, raw `build/cargo-*/` files and
the artifact's `demonstration.json`. Revalidation uses the retained
`collector-final/build.py::report` on `rust1-final/build`; it starts no process.
For the experiment, #3985 invokes the opt-in flag from its hosted `check.yml`
settings and collects matching job/setup/cache logs as described above.
