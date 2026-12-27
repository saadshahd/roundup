# CI check choices

Status: Accepted

## Decision

### `check.yml`: what runs

- A draft run is named `Draft check`, so trusted downstream workflows can tell a skipped draft event apart after the PR becomes ready.
- A draft head is skipped because its Builder is still pushing red tests; `ready_for_review` checks the finished head.
- A newer push cancels an older PR run, but a running `main` run finishes (`scenarios/ci-mac.md`).
- PR lanes start with the push, beside `pre` and both reviews; merge waits for `check`, `rules`, `review` and `critic`, so no head merges unreviewed.
- A PR tests what its diff reaches, a `main` push what changed since the newest green `main` commit (a replaced or red run leaves that commit behind), and an empty base, the nightly's, everything.
- `plan` installs no Rust toolchain: `affected.py` reads the crates from the `Cargo.toml` files. Installing cargo took 23-25 s of every plan, and cargo needs rustc and every dependency's manifest to resolve features. The cost is a second reader of Cargo's rules, so `crates.test.py` compares it with `cargo metadata` in the `apple` job, which every Rust diff starts, and fails on any difference. `plan` has its own OVH pool because light jobs once held it back 7 min.
- `plan` checks out depth 2 and deepens a push run to its base: a full fetch of every branch took 1 to 47 min.
- A branch revived from before the 2026-11-03 history rewrite is refused, since it holds the old history.
- A red nightly is rerun once as a dispatch and filed if red again, because `watch.yml` reads only `push` runs, a run in progress cannot rerun itself and a dispatch writes no cache.

### `check.yml`: lanes and time

- `plan` packs the test binaries a diff reaches into Rust lanes by measured seconds (`rust_lanes()`), up to 75 s of tests each: fixed nextest profiles gave a small diff 15 machines, some for one second of tests, while the queue held every run back.
- A Rust lane runs eight test threads on four vCPUs, since most tests wait; a test that starves at that names its `threads-required` in `.config/nextest.toml`.
- Each Rust lane builds only its own binaries, under `--workspace`, so it restores what `main` built; a filter keeps a helper crate's anchor test out of the lane that only needs its program.
- The Rust lanes share one saved build, which one job packs without its test programs: each lane links the few it runs, and five images of them did not fit the packing lanes' time.
- A Rust lane whose build holds no crate that opens windows does not install the libraries of those crates: `apt-get` took 37 s of a 60 s setup. A lane that needs one and lacks it fails to build, so a wrong plan is never green.
- The saved build starts to download before the toolchain is there, so its key names the pinned toolchain file, not what `rustc` prints. Cargo compares the compiler itself.
- Web shards are the fewest that keep each within the time budget on measured durations, heavy files counted whole (16 shards and 5 Rust lanes once cut burst slots from 31 to 21).
- The test sequencer gives each file, longest first, to the shard it makes finish soonest.
- Rust and web jobs allow long timeouts because a cold cache under a full runner pool makes setup build `rupd` for up to 16 min.
- A PR's changed web tests run first, in the projects that start no Chrome or daemon, so their author reads their own failure early.
- `rupd`, `rup` and the test core for web shards are built once per Rust source tree and cached, so a PR with no Rust change compiles nothing.
- A shard that misses that cache starts beside `daemon` and waits for it after setup.
- Only shard 1 installs WebKit, since the sequencer pins `*_webkit.test.*` there.
- U26's concurrent cold Chromium run is its runner's first browser command. Its held-startup tests run once on a runner of their own (`chromium held`), side by side: each waits out a real 20 to 60 s deadline on its own browsers, so one after another they took 116 s of waiting, and beside `chromium faults` their tracer would lose events to its bursts.
- Support tests run once there too, not about 10 s in every shard.
- On a PR, Clippy for macOS runs inside `mac`, so one macOS runner and cache serve both; a push keeps `mac-clippy` beside it, which reuses the cache `mac` saves.
- The cold desktop build (330 s) observes `main` pushes only; on a PR, `just clippy` in `mac` catches the deprecation warning it looks for.
- R24's opt-in producer builds in `mac` so its state holds it, without a second macOS job.
- A PR takes one Mac: five run at once for the whole repository, and live runs waited 5 to 14 min for a second one.
- `mac` compiles on the state its newest `main` run uploaded as an artifact, not a cache, whose space the repository shares; the nightly starts cold, so no state is older than what a day of pushes changed.
- That state is one squashfs image, mounted under an overlay: a hosted disk took 45 s to unpack the 10 GB of a Rust lane, and 1 to 3 min with the zip around it; the 5 GB image with the linked programs in it downloads in 21 s over 16 connections and is mounted at once.
- macOS mounts neither squashfs nor an overlay, so there the state is an archive, unpacked as it downloads: a disk image with a write layer took as long to fetch, 206 s to pack against 52 s, and made the first build read through it 69 s.
- A lane packs its state at most every 15 minutes: one an hour old was 172 files behind, and each lane compiled for 109 to 183 s.
- Incremental builds stay on: a change to `contracts` compiled in 46 s with them and in 136 s without.
- `apple` starts on such an artifact too, the lint's incremental state in it: that state doubles the artifact, and a change in `contracts`, which most crates read, checks in half the time.
- `contracts` and `observers` start on such an artifact too. C4's three observers run on a machine each, with an artifact each: on one machine they shared four cores, and each waited for the 3 GB of all.
- C4's probe methods are declared together, one for each exposure, so one build proves what a build for each did; the undeclared handlers are a build of their own, on their own machine.
- `observers` (C9b) builds the shipped `rupd` with fat LTO, which runs on one core for about 3.5 min and has no faster equal: a cheaper profile gives another size, and the PRs it stopped were 0.05-0.5 % over the cap. So it starts on a PR only when the release `rupd` can read the diff (the `release` selector), and on every Rust push. The selector cannot fall behind: the job fails when Cargo's list of the files that build read names one the selector leaves out.
- The `rupd` and `rup` that ship hold no test-only feature, so `mac` builds them in their own folder beside the tests.
- No test of `mac` starts before every build ends, since some wait for a set time. A `main` run that starts cold builds every target, so the state it uploads holds them all.
- `apple` lints the macOS cfgs on Linux: its C compiler (`apple-cc.sh`) writes empty objects, as a lint links nothing.
- Sparse checkouts skip 2.3 GB of perf evidence that no command there reads.
- `mac` installs no Node packages (44 s install, 50 s cache save); packaging installs them in `bundle-build`.
- Main-only release builds run beside the full tests to keep each macOS job short; that job's 75 min allows C9b and S1 in a row.
- They run one after the other: a main run then holds at most four Macs, and releases some 12 min later.

### `check.yml`: results

- A failed lane turns `check` red at once through a failed check run named `check` carrying the run's id, which `check` clears once every lane passes, in any attempt.
- A draft run's skipped `check` takes another name: GitHub counts a skipped required check as passed, which once let a red head merge (#5430).
- A PR, push or nightly accepts planned lane skips; failed or cancelled lanes never pass.
- `check` runs under `always()`, not `!cancelled()`: a cancelled run must not skip it, since a skipped required check passes. A PR waits for one machine there, not two, as `check` reads every lane itself and `lanes` runs on `main`'s events only.
- A dispatched run (`beside.sh`) puts this branch's check files on `main` and on the merge, with fixed dates, so `HEAD^1` differs by the PR's own change alone and every job sees the same commits.
- A push run that skips a main-only job after its lanes passed fails, naming the job.
- Only `cache-sweep` writes caches and reads PRs: it keeps `main`'s newest entry per family, fails over 9 GB and deletes nothing when it cannot read the open PRs.
- A failed publish leaves `check` as it was, and `publish` uploads the Dev feed before the Stable artifact.
- `publish` needs a status function in its condition because `first` is skipped on a push and the skip reaches every descendant.
- The workflow's default token is read-only; only `publish` widens it.

### What a diff reaches (`loop/affected.py`)

- A crate test or build script that reads a file outside its crate and dependencies is in a table, and `RustReads` in `affected.test.py` fails when a Rust file names a path the table lacks.
- A test binary that reads the text of every crate's `tests/` folder (`TESTS_READERS`) joins the diff of a test file.
- The macOS build of libghostty-vt runs in no Linux job, so its inputs start `mac` (runs 49801156883 and 49825617875).
- The `browser` part of `chromium` also reads the closure of the page it opens; `entry` builds the App and measures it.
- `vendor/` reaches every crate. The App server compiles a page with the App's configuration, styles and contracts, which a text scan cannot follow, so those paths are listed.
- `web_count` copies the time model of `shardSequencer.ts`, which places the files: the count only sizes the matrix.

### Runners and caches (`.github/actions/setup`)

- Unused toolchains are deleted only when the image has under 40 GB free, in the background, since deleting takes over 3 min.
- Browser and apt downloads run in the background and later steps join them; `--with-deps` runs only when `ldd` finds a library missing, because its mirror once took 22 min.
- The browser package installs before `setup-node`, into its own prefix.
- Downloaded Tauri `.deb` files are cached under a key that changes with `action.yml`, with older entries still restored.
- Linux builds omit debug symbols (target once grew to 37 GB and filled the disk); every job that restores the cache sets the same values, since its key hashes them.
- macOS builds the workspace crates with line tables only, set in `$CARGO_HOME` so it stays out of the cache key.
- One cache key per OS serves every workspace build; only a job that builds the whole workspace saves it, and experiment PRs use their own namespace.
- On macOS a file holding the build plan's hash steers rust-cache's key and is removed after the restore, so `affected.py` does not count it.
- rust-cache stores no path dependency, so `vendor/` builds have their own cache, and their sources take a fixed old mtime so cargo calls them fresh.
- `node_modules`, `postinstall` output included, is one image keyed by every install input, mounted on Linux and a cache entry on macOS; no pull request saves it, and only jobs it helps opt in.
- `setup-node` v5 would turn on a pnpm store cache a hit never uses, so it is off.
- `gh pr edit --attach` needs gh 2.102.0.
- The prepared boxd image holds only agent-browser's Chrome, so it is linked onto the system path; `AGENT_BROWSER_EXECUTABLE_PATH` would relaunch profile sessions on a blank page.
- boxd starts jobs without `SHELL`, so lanes name the login shell as a user's session does.
- U26's file-fault tracer needs kernel features boxd lacks, so only hosted shards run it.

### Nextest

- A failing test stops no other, and a flaky one is retried once and listed in the job summary.
- A test that bounds real elapsed time runs alone and first, and is never retried: a slow run is what it exists to catch.
- AppKit observers share one group because full screen on one changes the others' work area.
- The `mac` profile holds the tests that take a macOS path and B6's cleanup tests, whose exit confirmation differs by host PTY, with DC12684c's caller tests, since a Mac hides Apple's programs' environments; Linux runs the whole suite.
- `rust-seconds.json` holds the seconds each binary keeps a lane busy, its wide tests and full test groups counted; `rust_seconds.py` rewrites it from a green run.
- Real-Claude tests are capped because each uses up to 370 MB, and B21 reserves the group so its 8 s bound holds.

### Chromium fault tracer (`tools/chromium-faults/observe.py`)

- The tracer outlives the 35-minute web job, or a passing test leaves incomplete evidence.
- Console output is one nonblocking write that is disabled after a short one, on a reopened descriptor, so a full pipe never blocks or replaces the command's exit status.
- A snapshot cannot prove a fault completed, because completion records cross per-CPU buffers; only a vanished task proves termination.
- `sudo` already forwards signals, so `timeout` must not send a second INT: bpftrace takes it as a hard stop and drops its final evidence.
- A lost-event count or a kernel error invalidates the evidence even past the diagnostic cap.

### Lint exclusions (`packages/lint/typos.toml`)

- `debt.json`, perf observations, patches and the Phone page's xterm.js hold exact tool output or minified names that are not our spelling.
- `edn` names a data notation and `nwe` is a deliberate misspelling a Daemon test quotes.

### Other tools

- `install.sh` sends `GITHUB_TOKEN` to the release API call only, which rate-limits shared addresses, and reads JSON with `sed` because a clean Mac has no `jq`.
- The sidecar (`packages/sidecar/list.mjs`) lists all sessions too, since the SDK's directory queries miss subfolder-only and deleted-Worktree ones.
- Its `destination` with `prepare` releases the SDK's empty reservation, after publication has recorded ownership, so the no-clobber writer can use the path.
- E14's collector must outlive the longest job, keeps samples in memory until the lane ends (a write can block for over a second) and samples in the supervising process so an error is not lost; its lane list is a copy because it also runs outside the checkout.
- The migration guard allows only the exact recorded collisions, whatever the base tree holds.
- The web-assertion baseline is approved by independent review and then only shrinks, or swaps an identity one-to-one.
- The pre-push hook judges a snapshot of each pushed commit, against both the remote's merge base and `origin/main`, so merged-in lines stay unjudged.
