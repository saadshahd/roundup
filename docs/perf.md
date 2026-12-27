# Perf

Rule 7's budgets and what measures each. PRINCIPLES.md P17 holds the user-facing numbers below (the Gates and Observers `scenarios/perf-principle.md` cites): typing echo p95 at most 2 ms above a plain terminal (`probe.py N pty` against `probe.py N daemon`, ten Agents working), web view memory at most 400 MB (`footprint` of the WebKit content process, 10 Agents and 10 Terminals opened once), and idle CPU under 1% of a core over 30 minutes for every roundup process and its children. The 16 ms keystroke row and the 5% idle row are the limits `just perf-keystroke` and `just perf` enforce; P17's numbers are the bar a performance PR meets. Linux VM numbers are Linux numbers. The macOS baseline was recorded on a laptop in ordinary use (load 4 to 7 on 16 cores, 0.25 to 0.45 per core), not an idle one, so it is a baseline for that machine under that load.

| Budget | Measured by | Where |
|---|---|---|
| Daemon cold start < 300 ms | `just perf` (`cold_start_ms`: spawn `rupd` to its first `daemon.ping` reply) | any machine; the App's cold start to a visible window is manual |
| Cold plugin materialization < 300 ms | `just perf` (`cold_plugin_materialization_ms`: pinned Q11 plugins into fresh empty storage) | any machine; 10% regression against its recorded Linux baseline |
| Spawn: roundup's part p95 at most 300 ms (G2g) | `just perf` (the `spawn` rows: 10 Agents per mode, `worktrees` on and off, in a clone of this repository with the real `claude`, from `agent.spawn` to the first Terminal frame; roundup's part is the `spawn_trace` stage sum, `claude start` is Claude Code's and is only reported; `perf --spawn-only` runs it alone) | any machine with `claude` on `PATH`; without one it prints `spawn: skipped, no claude` |
| 10 idle Agents < 150 MB extra RSS | `just perf` (`rss_extra_mb`: the Daemon's growth with ten login-shell Terminals) | any machine; the Agents' own processes are manual |
| Keystroke echo p95 at most 2 ms above a plain terminal (FC8936d) | `just perf-keystroke --plain-p95-ms <p95 of probe.py N pty>`, only when the user asks ([native keystroke runbook](perf-keystroke.md)); the Daemon's figure is `probe.py N daemon` on the same Mac in one session | the macOS App only |
| Web view memory under 400 MB with 10 Agents and 10 Terminals opened once (FC8936e) | `webview_footprint_mb`: `footprint <pid>` of the App's WebKit content process saved to a file and passed as `just perf --webview-footprint <file>`; a regression above 10% against a stored baseline fails as R16 says | the user's Mac only; no Linux run opens the App |
| Web view memory observer (U8892e) | `just perf-footprint --agents 10 --terminals 10 [--pid <pid>]` after the 10 Agents and 10 Terminals were opened once: runs `footprint <pid>`, saves `target/perf-webview-footprint.txt` for `just perf --webview-footprint`, prints `footprint <pid>: <MB> MB`; exit 1 above 400, 2 for fewer than 10 of either or no single content process; `--drive --detail --evidence <dir> --soak-minutes N` samples N minutes of use into `<dir>/soak.json` and judges nothing | the user's Mac only; the opening is the driver's, which passes its counts |
| Switcher open < 80 ms and switch < 32 ms p95 | `just perf-keystroke` idle run (SP4): after the typing, on the `tree-40` Project with a second shell Terminal, 110 opens and 110 switches, the first 10 of each discarded | the macOS App only |
| Regression above 10% fails | `just perf`: stored class baseline, or R16 same-job merge-base/head pair on an uncalibrated supported Builder | same class; paired builds share one host/job |
| 100-tool-use loop's hook-process cost stays within a fixed limit | `just perf` (`hook_loop_ms`: 200 `rup signal` calls against a fresh Daemon, H15) | any machine; limit-only on the stored path, paired regression on uncalibrated Builders |
| An idle Daemon writes nothing and stays under 1% of one core (FC8936c: the soak's 30 min CPU-time deltas of every roundup process and its children; `idle_cpu_percent` here reads the Daemon alone) | `just perf` (`idle_writes` and `idle_cpu_percent`: 4 s after the ten Terminals settle, IP7168c) | any machine; limit-only on the stored path, paired regression on uncalibrated Builders |
| A panel click reaches its next render within 50 ms p95 (EP17) | `just perf` (`panel_click_p50_ms` and `panel_click_p95_ms`: `rupd --attached --notify-bound` with the echo Extension approved for `panel`; 200 `panel.click` calls on the attested connection, the first 10 discarded, each timed to its `panel.changed` for the next render) | any machine; limit-only (50 ms on p95), so with one 16.7 ms frame to draw the loop stays under 100 ms |

**H15's hook cost.** `rup signal` cost 3.8 ms wall and 4.3 ms CPU per call on architect-swarm's Mac before H15 (read by hand, not committed), about 760 ms wall for the 200 calls (`PreToolUse` and `PostToolUse`) a 100-tool-use loop makes. The replay rule in `crates/agents/tests/state_events.rs`, which also replays each fixture's titles and compares the whole Status, finds no event in `STATE_EVENTS` prunable: `PreToolUse`'s Signal is what lets A2's star hold (`crates/agents/src/claude_code/mod.rs`) tell a star that may precede a dialog from one that may not. `STATE_EVENTS` keeps all nine events and a tool use still costs two `rup signal` calls. The one saving is a current-thread runtime in `crates/rup/src/main.rs`, so `rup signal` runs one OS thread (`h15_rup_signal_never_runs_more_than_one_os_thread`, `crates/rup/tests/signal.rs`). `hook_loop_ms` is the wall time of 200 sequential `rup signal` calls against a fresh Daemon; on the stored path it is limit-only, with no baseline and no R13 skip. R16's uncalibrated-Builder pair additionally compares its head value with base under the paired load rule. Its `limit` of 2000 ms is a gross tripwire, not a saving: the figure was read by hand and is not committed. The end-to-end check, with the real settings `agent.spawn` writes, is `h15_every_hook_call_of_a_hundred_tool_use_loop_is_answered_and_the_final_stop_leaves_the_agent_idle` (`crates/rup/tests/e2e.rs`).

**IP7168c's idle window.** After the ten Terminals' login shells settle for 1 s, `just perf` watches the fresh Daemon for 4 s. `idle_writes` is 1 when `PRAGMA data_version` differs at the end of the window (another connection committed to the Project database, read through a read-only connection) and 0 when it does not. Its limit is 0.5, so a median of 0 passes and 1 fails. `idle_cpu_percent` is the Daemon's CPU time over the window as a share of one core. Its limit is 1 (it was 5, a tripwire) above the measured 1.6 on the Mac (range 1.4 to 2.0 over five runs, load 4 to 5 on 16 cores); nearly all of it is the memory guard's once-a-second process scan (AMG4). An empty Project keeps each commit cheap, so `idle_writes`, not `idle_cpu_percent`, is the metric that catches a clock that writes.

`just perf` runs a fresh Daemon 11 times, takes each metric's median, prints the range and each run's load average, writes `target/perf.json` and exits 1 on a miss. Run it on a quiet machine; retain busy runs with their load and skip reasons, then repeat them without counting them as clean evidence. A metric fails above its `limit`, or above its selected comparison value by more than 10% plus its existing `noise` allowance. R16 below specifies the same-job fallback; this specification PR adds acceptance, not an implemented perf pass.

CI build measurements are separate from runtime budgets. Cache lookup, saved-entry download/unpack, compilation, linking and full job duration need separate intervals; a cold-cache rebuild is not cache restore time. A secondary startup timer must measure the same spawn-to-first-successful-ping interval as `just perf`, against the same reference/head binaries on one host. Changing the timer supplies no runtime improvement and changes none of the budgets above.

**Q11's cold plugin materialization.** Each release `perf` run materializes the pinned plugin bundle into a new empty temporary directory. Only `plugins::materialize` is timed; `bundle.validate()` must then succeed or the observer exits 2. The median is printed as `cold_plugin_materialization_ms` and retained in `target/perf.json`. Its rule 7 limit remains 300 ms on every OS at every load. Regression above the recorded Linux baseline by more than 10% plus the clock-resolution allowance fails (exit 1), using the same R13 load rule as other latencies. `just check` verifies empty-directory materialization and validation without a wall-clock assertion (`q11_cold_materialization_produces_a_valid_bundle`).

Q11's Linux baseline is 11.940635 ms, the median of nine eleven-sample release observations on 2026-10-14 (Ubuntu 24.04, four available CPUs, AMD EPYC 7763 64-Core Processor, rustc 1.99.0). The nine medians were 11.889899, 11.971422, 12.378832, 11.931701, 11.680185, 11.874712, 11.944743, 11.940635 and 12.034941 ms (max/median 1.037, min/median 0.978); median load per CPU was 0.60–1.20. The probe is commit `9ff3cf3e` in [#1762](https://github.com/saadshahd/roundup/pull/1762); this baseline applies to that Linux machine class, not macOS. The clock-resolution allowance is 0.001 ms, and R13's Linux threshold is 2.0 load per CPU. The 300 ms hard limit applies even when load skips the regression comparison; macOS has the hard limit until its own baseline is measured. Tests `r8_the_committed_limits_are_rule_sevens_budgets` and `r9_a_value_at_a_committed_limit_passes_and_the_next_one_fails`, `q11_cold_plugin_materialization_rejects_a_release_regression_below_the_hard_limit` and `q11_perf_reports_cold_plugin_materialization_and_fails_an_over_budget_median` exercise the gates with synthetic samples, never clock assertions.

## Perf work and evidence (R25–R27)

RPC perf dispositions live beside each method in `crates/contracts/src/declarations.rs` and reach consumers through `contracts::methods::metadata()`. The single `c5459b_missing_metadata_names_the_field` observer checks completeness. `crates/perf/budgets.json` holds measured budgets only. Metadata adds no metric and waives no R7 measurement. Off-path is a workload disposition, never a claim that a method is fast. Review a changed method's disposition against its behavior.

Every perf repair PR carries a table with metric/unit, before/after values, reference commits, exact observer command, host class, physical host identity and run/session identity. Compare the same observer command on one host in one session, changing only reference binaries or repaired code. Retain reports, failures, skips and exit codes. Isolate probe changes by running old/new probes against the same binaries before attributing a difference. Another host or command supplies diagnosis, never the required pair.

The existing `budget` test target validates every added, changed or removed baseline against the actual Git base/head, independently of R8's pins. CI's `BASE` selects the main-side parent of its tested merge; a local branch uses `git merge-base origin/main HEAD`. On main, compare its first parent. Unreadable Git versions fail. Unchanged baselines need no new evidence.

Commit `crates/perf/baseline-pairs.json` beside `budgets.json` for baseline edits. It is an array with one matching entry per changed metric/class and old/new value. Additions/removals explicitly use `null`; omitted fields fail. For example (schema only, **not measurement evidence**):

```json
[{
  "metric": "ping_p95_ms", "class": "linux-9v45", "old": null, "new": 0.025,
  "before": {"metric": "ping_p95_ms", "class": "linux-9v45", "measurement": 0.024, "unit": "ms", "reference": "<full before commit id>", "command": "just perf --runs 11", "host": "<physical VM identity>", "session": "<one observation session>", "report": "crates/perf/evidence/before.json"},
  "after": {"metric": "ping_p95_ms", "class": "linux-9v45", "measurement": 0.025, "unit": "ms", "reference": "<full after commit id>", "command": "just perf --runs 11", "host": "<same VM identity>", "session": "<same observation session>", "report": "crates/perf/evidence/after.json"}
}]
```

Each report path must exist in the tested Git head and repeat its observation's fields exactly. Use `ms` or `MB`, full 40-character reference commits and distinct report paths. Reports can retain additional raw samples, exit codes, hashes and artifact paths; preserve the original observer output alongside those report facts. Measurements need not equal baselines: R16 calibration uses nine clean invocation medians. This pair is necessary evidence, never permission to raise a baseline. R16's diagnosis, calibration, provenance and independent observations, R8's pins and R13's load qualification still apply. The PR body table remains required policy even with committed evidence. This change supplies no baseline or performance pass.

### Execution hosts

| Issue | Host class | What runs where |
|---|---|---|
| [#3696](https://github.com/saadshahd/roundup/issues/3696) | `macos` | Write latency and full perf acceptance on the same qualified Mac; code work consumes its retained evidence. |
| [#3550](https://github.com/saadshahd/roundup/issues/3550) | `macos` | `just perf-keystroke` in the real release App webview on the required Mac. |
| [#3013](https://github.com/saadshahd/roundup/issues/3013) | `macos` | Native motion observation in the App on the required Mac. |
| [#3720](https://github.com/saadshahd/roundup/issues/3720) | `linux-9v45` | Same-host historical/current regression diagnosis and measured repair. |
| [#3760](https://github.com/saadshahd/roundup/issues/3760) | `linux-9v45` | Paired write-path timing and profiles on one qualified 9V45 host. |
| [#3971](https://github.com/saadshahd/roundup/issues/3971) | `linux-9v45` | Isolate write-stage scheduling and historical output-adapter cost for #3760. |
| [#3764](https://github.com/saadshahd/roundup/issues/3764) | `linux-9v45` | Qualify the execution lifetime and run dependent probes within that lifetime. |
| [#3706](https://github.com/saadshahd/roundup/issues/3706) | `linux-9v45` | R16 diagnosis, calibration and independent observer evidence on 9V45. |
| [#3848](https://github.com/saadshahd/roundup/issues/3848) | `any` | Live-method and committed-evidence Rust checks; no machine-specific measurement. |
| [#10184](https://github.com/saadshahd/roundup/issues/10184) | `any` / `linux-9v45` | R28 climbs: counts (bytes, git runs, writes, RSS) run on `any`; clock metrics run `--paired` on one qualified 9V45 host, each area's child Issue naming its host before code work. |

`any` means the result does not require a particular host; it never substitutes for unavailable hardware. Same-class and same-Mac requirements remain. Before code work whose acceptance needs an unavailable host, its Builder creates or reuses a scoped measurement Issue naming host, exact commands, reference commits and retained evidence, then a code Issue natively blocked by it. The measurement Issue owns observations; the code Issue consumes them. Reuse existing measurement prerequisites. Host qualification alone completes no observation, and a probe requiring a qualified host lifetime runs within it. The seven Issues above and their acceptance are unchanged here; their Builders own those splits, preserving dependencies and ownership. Unavailable hardware is an execution prerequisite. Only an observation the user's Mac alone can produce uses the Mac-request rule.

### Readings on a hosted Mac

`.github/ci/measure.sh <folder>` runs the words in `$MEASURE` and keeps every reading in the folder. A reading that fails hides no other, and the script still ends red. Start it from `check.yml` with the `measure` input.

| Words | What they read |
|---|---|
| `keystroke`, `flood`, `footprint`, `soak` | The App on today's default engine; a soak is 20 minutes of use |
| `gpu`, `footprint-gpu`, `soak-gpu` | The App with the GPU Terminal setting on |
| `one`, `one-flood`, `footprint-one`, `soak-one` | The App on Terminal views |
| `sessions` | herdr-core alone: memory by process and echo beside a flood with one session for all Terminals, four, and one each; and the time of each step of a session's start |
| `screen` | A picture of the Mac's screen |
| `bundle` | No reading; the App to download |

A flood runs twice, because the profile taken in the second run slows what it reads. `rupd` and `rup` build apart: built together, a Daemon feature links `rup` to libghostty-vt too, and it cannot start.

## Layout rewrites: audit cases

Evidence for `PRINCIPLES.md` P17.4. Source: the rupd data-oriented audit, 2026-12 (17 PRs merged, among them #11090, #11094, #11102, #11103, #11109, #11110, #11117, #11120, #11121, #11122, #11181, #11184, #11192, #11193, #11194). Times are micro-benches on one Mac under load, so allocation counts are the firm figure.

**A rewrite is kept when its measured pair shows a gain; it is dropped when it measures no faster.** Kept examples:

| Shape change | Before → after | PR |
|---|---|---|
| `terminal.list` clone, sort and JSON to find one owner → direct lookup | 63.7 µs → 71 ns | #11121 |
| byte-at-a-time ring copy → slice copy | 23.5 → 0.20 µs per 8 KB | #11090 |
| per-node `HashSet` → flat arrays by position | 439 → 121 µs at 1000 nodes | #11120 |
| JSON round trip of the Rail → typed read | 10.6 → 0.26 ms at 1000 nodes | #11117 |
| list every row to learn none qualifies → gate before the list | 29,623 → 0 allocations at 800 Todos | #11181 |

Dropped for no gain or no hot path: shaper row lists to inline capacity (capacity already reused, no steady-state allocation); glyph atlas map to a flat array (needs glyph-id interning, too large for ~2.4 µs per row); `Vec<bool>`, array of structs and hash tables in `gpu-terminal-host` (once per user action); Terminal slot hash map (slots already index a table with generation and flag bits); `HashMap<String, u64>` read cursors (a few entries, once per RPC).

**A cache is never the first fix; an existing one stays only while its measured with and without pair beats every redesign tried against it** (`PRINCIPLES.md` P17.2). The audit measured these six and kept them:

| Cache | With → without | Redesign tried |
|---|---|---|
| GPUI frame bridge row cache | 67.0 → 307.1 µs per frame | #11094 cut its cost; no layout beat it |
| Shaper run cache | 2.4 → 10.0 µs per row | redesign measured 2.4–2.5 µs, no gain |
| Link hit row cache | 14.2 → 32–40 µs per mouse move | none measured faster |
| Renderer row cache | reuse saves ~60% of frame time | none measured faster |
| Event log ring of the last 10k rows | 5.1 MB per Daemon | removal needs a second read connection and saves 2–4 MB |
| Worktree `PatchIds` `LruCache` | no redesign measured | none |

A PR that removes a cache, or keeps one the audit did not measure, carries the same before and after table (R25–R27).

## Off the hot path

Each declaration names its measured metrics or its exact off-path reason.
Read these through `contracts::methods::metadata()`; adding a method edits no perf registry.


## What is enforced, and what is not

Rule 7's 10% regression test is enforced for six metrics on Linux (including Q11) and five on macOS (below) — except that a time metric's regression test is skipped, loudly, when the machine is busier than its baseline's load (R13) — and is a gross tripwire for the rest. A latency miss on macOS is rerun on a quiet machine before it is believed. Measured on an isolated 2-vCPU boxd VM (AMD EPYC, load 2 to 4 from the runs themselves): 9 invocations of 11 runs each, the spread of the 9 medians against their median was

| Metric | max / median | min / median | Gate |
|---|---|---|---|
| `rss_extra_mb` | 1.05 | 0.93 | 10% + 0.05 MB |
| `ping_p95_ms` | 1.13 | 0.96 | 10% + 0.001 ms |
| `rail_tree_40_p95_ms` | 1.06 | 0.97 | 10% + 0.001 ms |
| `terminal_write_p95_ms` | 1.04 | 0.88 | 10% + 0.001 ms |
| `write_to_output_p95_ms` | 1.09 | 0.96 | 10% + 0.001 ms, limit 16 ms |
| `cold_start_ms` | 3.08 | 0.57 | limit 300 ms only: its median varies 3x between identical invocations, so no 10% test can hold |
| `rail_tree_10_p95_ms` | 1.66 | 0.51 | limit 2 ms only (about 8x its median): same reason |

`noise` is an absolute floor for the clock's resolution, not slack: it is 0.05 MB on a 1.6 MB metric and 1 microsecond on latencies of 25 to 265 microseconds. The worst observed ratio (1.13, `ping`) is a 0.5 microsecond overshoot that the floor covers; with only 9 invocations, one false fail in a few dozen runs is expected, so rerun before believing a single fail. The `linux-boxd` baselines are the medians of those 9 invocations and are valid for that VM class only. The `macos` baselines are in the next section; the `limit`s hold anywhere. Accept a baseline only after the R16 diagnosis, calibration and independent observations below, with R26 committed paired evidence and the repair table above. Keep OS/class keys and provenance separate; copying one run's medians and explaining them does not establish a baseline.

## Linux Builder classes (R16 specification)

R16 supports five distinct Builder identities. All require `ID=ubuntu`, `VERSION_ID=24.04`, architecture `x86_64`, online CPU set `0-3`, four available CPUs and unrestricted affinity `0-3`:

| Class | Exact CPU model | Baseline and provenance |
|---|---|---|
| Builder 9V45 | `AMD EPYC 9V45 96-Core Processor` | Measured on 9V45 only |
| Builder 7763 | `AMD EPYC 7763 64-Core Processor` | Measured on 7763 only |
| Builder 9V74 | `AMD EPYC 9V74 80-Core Processor` | Measured on 9V74 only |
| Builder 8573C | `INTEL(R) XEON(R) PLATINUM 8573C` | Measured on Intel 8573C only |
| Builder 8370C | `Intel(R) Xeon(R) Platinum 8370C CPU @ 2.80GHz` | Measured on Intel 8370C only |
| boxd | Historical two-vCPU VM | Existing boxd values and provenance retained separately |

Record host identity with these commands in the same process environment as the observer; keep the full output with every measurement report:

```sh
cat /etc/os-release
LC_ALL=C lscpu
cat /sys/devices/system/cpu/online
nproc
sed -n '/^Cpus_allowed_list:/p' /proc/self/status
uname -a
rustc -Vv
cargo -V
printf 'SHELL=%s\n' "$SHELL"
```

`nproc` reports available CPUs; the online set and process affinity must both be `0-3`. Compare the parsed distribution, version, architecture and full CPU model for exact equality; do not match an EPYC or Xeon family prefix. Record release toolchain/build settings, login-shell workload and binary hashes with the reports as R16 requires. Kernel and shell differences are diagnostic metadata, not CPU identity. CPU affinity or CPU-count rescaling cannot convert boxd, 7763, 9V45, 9V74, Intel 8573C or Intel 8370C into one another.

The identity evidence in #1266 records a 9V45 Builder at `79135f1a80b8a0adb16206bfe708a305192e000a`; it establishes the supported identity, not performance. A 7763 report cannot establish a 9V45 baseline even with identical Ubuntu and CPU counts. An unknown identity or any missing required identity field is an observer error (exit 2), naming the mismatch or missing input. Under the amended R16 acceptance, a supported Builder without complete measured baseline/provenance uses the same-job pair below. An identity error cannot reuse another class's values or report a clean pass. R16 assigns selection/report metadata to `r16_builder_selects_its_measured_class` and these rejections to `r16_unknown_or_incomplete_linux_class_is_an_observer_error`; these are implementation obligations for all five Builder identities.

The identity evidence in #1303 records an Intel 8573C Builder at `864f30961b41fede8579293e096df1bb888b79ba` on 2026-10-12: Ubuntu 24.04, x86_64, online CPUs and affinity `0-3`, four available CPUs, kernel `6.17.0-1022-azure`, rustc `1.99.0 (b940084d7 2026-09-28)` and cargo `1.99.0 (5f94df478 2026-08-27)`. This records identity only; AMD measurements establish no Intel baseline.

The identity evidence in #1313 records a 9V74 Builder at `243fbe8f6ba4fafdd8c02c73dae28087e2da9fce` on 2026-10-12: Ubuntu 24.04 (`ID=ubuntu`, `VERSION_ID=24.04`), x86_64, exact CPU model `AMD EPYC 9V74 80-Core Processor`, online CPUs and affinity `0-3`, four available CPUs, kernel `6.17.0-1022-azure`, rustc `1.99.0 (b940084d7 2026-09-28)`, cargo `1.99.0 (5f94df478 2026-08-27)` and shell `/bin/bash`. This records identity only. No other CPU class can establish its baseline or provenance.

The identity evidence in #1941 records an Intel 8370C Builder at `eecb35adbeab51e665db1cb4e778b2e0fb3dad1b`: Ubuntu 24.04.5 (`ID=ubuntu`, `VERSION_ID=24.04`), architecture `x86_64`, exact CPU model `Intel(R) Xeon(R) Platinum 8370C CPU @ 2.80GHz`, online CPUs `0-3`, four available CPUs and process affinity `0-3`. Diagnostic metadata: kernel `6.17.0-1022-azure`, rustc `1.99.0 (b940084d7 2026-09-28)`, cargo `1.99.0 (5f94df478 2026-08-27)` and shell `/bin/bash`. This is identity evidence only; its standalone preflight exit 2 is a qualification failure, not a `just perf` result or latency observation. No Daemon/probe build, timing or benchmark failure is claimed. No other CPU class establishes its baseline or provenance, including Intel 8573C.

#1266, #1303, #1313 and #1941 specify identities only; the Intel specification PR closes #1303 when its specification acceptance holds and the 9V74 specification PR uses `Refs #1313` and closes #1313 only when its specification acceptance holds; the 8370C specification PR uses `Refs #1941` and `Closes #1941` only when its specification acceptance holds. #1366 stays open for same-host Message latency evidence, #1361 for final combined latency acceptance and #1251 for observer implementation, independent calibration and completion observations. Measurement policy: for each newly measured class, including 9V74 and 8370C independently, R16 requires historical/current same-host diagnosis with nine alternating invocations of eleven fresh Daemons per reference, compatible identical probe bytes and isolation of probe changes using the same binaries, nine clean calibration invocations only after regression diagnosis and repair, then three separate clean eleven-Daemon observations on the implementation head with the baseline fixed. Retain every report, per-run metric and load, failed observation and repeat, exit code, reference commit, binary hash and exact command; retain and repeat busy invocations rather than counting them as clean. Diagnose and repair Daemon or probe regressions before accepting a baseline. This identity amendment supplies no evidence that either regression is absent.

### Class selection

`just perf` reads `/etc/os-release`, `lscpu`, `/sys/devices/system/cpu/online`, `/proc/self/status` and available CPUs (`crates/perf/src/machine.rs`). Exact R16 identity matching remains: narrowing a Builder's affinity cannot select boxd. Unknown identities and missing machine facts exit 2. Complete stored R16 calibration means all five Linux baseline metrics and non-empty class provenance in `crates/perf/classes.json`; those classes retain the existing stored-baseline path. Boxd and macOS behavior remains unchanged.

### Same-job fallback (R16 acceptance; implementation follows #4134)

Current code still rejects supported Builders without complete calibration. The amended acceptance makes this selection automatic:

```text
supported Builder
  complete stored R16 baseline → existing stored-class judgment
  absent or partial baseline   → same-job merge-base/head comparison
unknown or incomplete identity → exit 2
```

Resolve head to full `HEAD` and base to `git merge-base origin/main HEAD`. Build both revisions' release Daemon, CLI and required sidecar into separate owned locations with identical toolchain/settings; finish builds before measurement. Use the same head observer bytes, arguments and workload against both binaries on the same job/host. Default is one base invocation followed by one head invocation, eleven fresh Daemons each; additional pairs alternate base/head with equal counts. Compare invocation medians (median of invocation medians if repeated). No calibration, historical attribution, streak or multiple-host campaign is required. Commit source changes before claiming a gate.

For each budgeted head metric, fail above `base * 1.10 + existing noise`, including cold start, Rail-10, plugin materialization and hook-loop cost. Every head absolute limit still applies. Applicable stored-class comparisons, including Q11 on a partially calibrated 7763, also remain enforced. Exactly at a ceiling/limit passes; the next representable value fails. A base numeric miss stays visible and does not prevent head comparison. Neither path writes or raises stored baselines, limits, noise or load thresholds.

R13 latency qualification checks both sides against Linux's unchanged 2.0 load-per-CPU threshold. A busy side produces the metric/side/load/threshold skip in JSON, printed output and the summary; exit 0 with skips never proves no regression. RSS compares at every load; absolute limits always apply. Missing/invalid references, failed builds, incompatible common observer, missing reports/metrics/loads, unequal or zero invocation counts, mismatched host/boot identity and invalid numeric samples exit 2 naming the input or stage. A missing stored baseline on a supported Builder alone no longer exits 2. Valid numeric misses exit 1.

Retain comparison mode, both full source SHAs, host/job/boot identity, class/machine facts, observer/binary hashes, toolchain/settings, commands and invocation order, raw samples, medians, loads, skips, exits, startup logs and each metric's base/head/ceiling/limit verdict in `target/perf.json` and printed results. Retain failed observations too; clean up only owned checkouts/processes. An unavailable reference or observer incompatibility is an engineering repair, never a substituted baseline or passing gate.

Implementation proof is `cargo nextest run -p perf` using deterministic fixtures through production selection, orchestration, judgment and report seams: R16 names the paired edge, absolute-limit, load, invalid-input, metadata, partial-calibration and calibrated-path observers. Fixtures use temporary Git repositories and injected measurements/build results; no real timing assertion or expensive child build is needed. The calibrated fixture gives opposite stored/pair verdicts and proves no base build occurs. R10 defines exits; R22 continues to govern optional committed calibration evidence, independently of the paired gate.

The paired collector is `crates/perf/src/paired.rs`; its process adapter uses
Git's detached worktrees, Cargo's locked release builds and the existing sidecar
bundler. `--pairs N` requests N alternating invocations of each revision; `--runs`
and `--calls` apply equally to both. The default remains one pair of eleven fresh
Daemons per side. The gate retains command logs, observer metadata, individual
invocation reports and startup logs beside the selected output. Temporary source
worktrees and their build products are removed after collection; reports remain.

Stored calibration still follows R16's historical diagnosis, nine clean calibration invocations and three independent observations. R8 pins and R13 remain unchanged. This work supplies no new stored baseline, calibration or measured perf pass and changes no loop machinery. Tests can complete #4134's implementation acceptance without a calibration campaign.

### Builder 9V45 diagnosis (#3700, R16 steps 1 to 3)

No Builder baseline is recorded: the same-class comparison finds a regression, not a class mismatch, and R16 step 3 says to repair it before accepting baselines. The earlier 7763 figures (taken from `main` itself, with no historical comparison) are withdrawn; a 7763 baseline needs its own diagnosis on a 7763 host.

References: the commit that set the Linux baselines, `4862eed764476fe963ff779f9c4a02944bf0da2e` (2026-10-01), and `main` at `90df821c0` (2026-10-24), 21,720 added lines of Daemon and probe source apart. Both built with `cargo build --release -p rupd -p rup -p perf`, rustc 1.99.0; hashes, machine facts and raw diagnosis evidence belonged to the producing CI artifact. Reproduce nine rounds alternating the two on one VM (AMD EPYC 9V45, four CPUs), 11 fresh Daemons each: historical `perf --runs 11 --rupd <hist>/rupd --out historical-N.json`, current `perf --runs 11 --budgets <scratch>/budgets.json --out current-N.json`, where the scratch `budgets.json` and `classes.json` copy `linux-boxd` into `linux-9v45` so the current binary runs. Every report, log and exit code is kept (`historical-N.*`: exit 0; `current-N.*`: exit 1, the ceilings missed). Loads were 1.6 to 3.8 on four CPUs, under R13's 2.0 per CPU, so every invocation is clean.

| Metric | Historical median | Ceiling (×1.10 + noise) | Current median | Current invocations over ceiling |
|---|---|---|---|---|
| `ping_p95_ms` | 0.0358 | 0.0404 | 0.0700 | 9 of 9 |
| `rail_tree_40_p95_ms` | 0.1917 | 0.2119 | 0.3575 | 9 of 9 |
| `rss_extra_mb` | 2.5195 | 2.8215 | 3.0742 | 9 of 9 |
| `terminal_write_p95_ms` | 0.0624 | 0.0697 | 0.1077 | 9 of 9 |
| `write_to_output_p95_ms` | 0.1108 | 0.1229 | 0.1629 | 9 of 9 |

Conclusion per metric: the historical reference misses the boxd ceilings by a factor near 1.4 (`ping_p95_ms` 0.0358 against 0.025), which is class; current `main` is a further 1.5 to 2 times slower than the historical reference on the same VM, which is a regression that class does not excuse. `ping_p95_ms`, `terminal_write_p95_ms` and `write_to_output_p95_ms` keep step 3 in full; `rail_tree_40_p95_ms` is covered by the user's 0.71 ms settlement (its 0.3575 is under it); `rss_extra_mb` rose 0.55 MB and stays far under 150 MB.

Probe isolation failed and is recorded rather than hidden: the historical probe against today's `rupd` and today's probe against the historical `rupd` both exit 2 (`rail.createGroup` and `rail.createWorkstream` not found; `newprobe-histdaemon-N` and `oldprobe-curdaemon-N`). A first-parent `git bisect` between the two also skipped most steps, because intermediate commits do not build or write a report. #3720 owns the repair and the isolation; #3700 stays blocked on it. The sidecar is not the cause (rule 7 cold start about 30 ms, ten idle Agents about 3 MB extra). The macOS write-path figures belong to #3696, whose owner direction records the 16 ms delay as fixed.

## macOS baseline

Recorded on one Apple M4 Max laptop (16 cores); the key is the OS only, so the numbers are valid for that machine class: `macos-latest` in CI or a slower Mac would be judged against an M4 Max and needs its own baseline before it is gated. The machine was in ordinary use, not idle (a developer's laptop is never idle). Its load average was 4 to 7, which is 0.25 to 0.45 per core. The baseline is 9 invocations of 11 runs each. The spread of the 9 medians against their median:

| Metric | max / median | Gate on macOS |
|---|---|---|
| `cold_start_ms` | 1.07 | 10% + 0.3 ms, limit 300 ms (Linux: limit only) |
| `rss_extra_mb` | 1.01 | 10% + 0.05 MB, limit 150 MB |
| `rail_tree_40_p95_ms` | 1.07 | 10% + 0.001 ms |
| `terminal_write_p95_ms` | 1.09 | 10% + 0.001 ms |
| `write_to_output_p95_ms` | 1.09 | 10% + 0.001 ms, limit 16 ms |
| `ping_p95_ms` | 1.19 | none: 4 microseconds of jitter on 24 is 19% |
| `rail_tree_10_p95_ms` | 1.19 | none: same |
| keystroke p95 in WKWebView (`just perf-keystroke`) | 11 to 14 ms across 9 runs of 1000 keys | limit 16 ms only: it is whole milliseconds and a frame is 16.7 ms, so 10% is under one tick |

macOS cold start is stable (1.07) where the Linux VM's was not (3.08), so it is gated here.

**Load changes latency far more than 10%.** The same 7 metrics with 8 busy loops running (load 7 to 14): cold start x1.4, `ping` x2.1, `write_to_output` x2.2, `rail.tree` 10 Groups x8, 40 Groups x1.0 to 1.9 and widely spread; `rss_extra_mb` did not move (3.10 against a median of 3.14, committed as 3.1 because clippy rejects a literal that looks like pi). So a latency miss on a busy machine proves nothing, and a memory miss proves a lot.

**Observed false fail.** A `just perf` at load 7.5 (the baseline's loads were 0.25 to 0.45 per core, above) put `write_to_output_p95_ms` at 0.064 ms against a ceiling of 0.063 ms and failed; nothing had regressed. Each time metric with a baseline carries a `max_load_per_cpu` per OS in `budgets.json` (R13, `scenarios/perf.md`); above it, that metric's regression test is skipped, its `limit` still applies, and the run prints why. `target/perf.json` carries a `skipped` key (one entry per skipped metric, empty when none), and whenever at least one test was skipped the run's last printed line is `skipped <n> regression tests: load <x> per cpu`.

**A latency miss on macOS is rerun on a quiet machine before it is believed; a memory miss is believed at any load.**

**Real regression or noise.** Look at the load printed for each run first. A real regression moves the median above the ceiling in three reruns at the load of the baseline (up to about 0.45 per core) and does not track the load; noise falls back under the ceiling when the machine quiets, and the miss and the load rise together. A memory miss is real whatever the load. A new baseline requires R16 diagnosis/calibration and R26 same-host paired evidence, never copying a single report's medians.

## macOS `cold_start_ms` and `rail_tree_40_p95_ms` (#3696)

The closed #3696 investigation attributed startup connection handoff and Rail read work; its raw measurements lived in the producing CI artifacts. The macOS baseline and load qualifications above remain the comparison rules.

### R24 idle App observer

`perf-idle` implements the six-phase release observer; its Linux tests establish parsing and comparison only. **No native idle measurement or calibration is recorded here.** Existing budgets and ADR 0001's WKWebView remain unchanged. #3777 delivered release-profile acceptance; its implementation #3807 must merge before a real calibration. Apply R27's host-split policy above before code work.

```text
Linux: recorded samples → protocol/membership/accounting/limits/report tests
Mac:   isolated release App → ten: focused → unfocused → hidden
                              one: focused → unfocused → hidden
       → Activity Monitor cross-check → cursor attribution → calibration
```

An authorized local agent checks out the implementation commit named in the
separate measurement work order, installs the frozen dependencies, and verifies
#3807 is on that checkout. Stop other builds/tests for the observation. Never use
personal App data, a real vendor executable, sudo, App Nap overrides or the
keystroke/frame workload. `ROUNDUP_ALLOW_WINDOW` must be exactly `1`; both the
recipe and direct executable refuse missing authorization before building,
launching or changing focus, and refuse a non-macOS host even with opt-in.
Linux/CI agents never set it.

Plug in AC power first. The observer takes no host input file (R11183d): it reads
the power source and Low Power Mode from `pmset`, the release settings from
`Cargo.toml`'s `[profile.release]` table and `rustc -V`, and parses one `top -c d`
sample and one `footprint -f bytes` ledger of its own PID, keeping every command's
output in the evidence folder. On battery power it ends before launch with
`power source Battery Power: connect AC power before an idle round`.

The observer refuses unknown formats,
missing metrics and denied commands; never interpret them as zero. Platform
`top` uses `-c d` for interval event counts and one-core CPU; the initial block
has invalid since-launch accounting and is discarded. `-F -R` avoids framework
and memory-map traversal during CPU sampling. All included PIDs are selected by
repeated `-pid PID`; each block must contain all of them. Receipt timestamps
supply elapsed intervals, including nonuniform ones; gaps above 2.5 s invalidate
the phase. At least 60 s of subsequent intervals is required. Only after top is
stopped does `footprint -p PID -f bytes` acquire each per-process auxiliary
`phys_footprint` ledger. Its `phys_footprint_peak`, RSS and derived totals are not
accepted. Formatted K/M/G values use binary units; reports use decimal MB.

Exact release commands (the recipe runs these after its guards):

```sh
pnpm install --frozen-lockfile
VITE_ROUNDUP_IDLE_PERF=1 pnpm --filter desktop exec vite build --outDir "$PWD/target/perf-idle-dist" --emptyOutDir
TAURI_CONFIG="$(jq -nc --arg dist "$PWD/target/perf-idle-dist" '{build: {frontendDist: $dist}}')" \
  cargo build --release -p rupd -p rup -p desktop \
    --features desktop/custom-protocol,desktop/idle-perf --target-dir target/perf-idle-app
cargo build --release -p perf --bin perf-idle
ROUNDUP_ALLOW_WINDOW=1 just perf-idle
# Or reuse that exact build without rebuilding:
ROUNDUP_ALLOW_WINDOW=1 target/release/perf-idle
```

The commands above are a **needs-mac handoff**, never instructions for a Linux
Builder. Allow roughly ten minutes plus state changes. Each console prompt names
the Agent count and requested state. Focus the selected Terminal with its normal
blinking cursor; for unfocused, focus another window while leaving roundup fully
visible; for hidden, use native App hide. Do not type into the workload. The
observer waits for actual native/webview evidence, then settles at least five
seconds and samples. It retains transitions, output and non-idle Status as errors.
After ten Agents it removes nine, retaining the same selected Agent/Terminal.
Renderer, CSS/physical dimensions, scale, executable hashes and declared
configuration must agree. Hidden `document.visibilityState` is recorded as
observed: an AppKit hide receipt does not imply a hidden webview document.
After the final sample, unhide, wait five seconds and close only this run's App
window (Command-W) within the prompted deadline; Command-Q skips the checkpoint; the final renderer checkpoint must drain
before exit. A kill, timeout, partial journal or missing checkpoint is exit 2.

Process discovery uses installed sysinfo inventories/start identities and a
read-only libSystem responsibility query through Python's standard `ctypes`.
The [same platform lookup is used by Chromium](https://chromium.googlesource.com/chromium/src/+/refs/tags/134.0.6998.28/base/process/process_info_mac.mm).
It admits roundup, its owned rupd and every associated WebKit WebContent/GPU/
Networking helper once, including XPC helpers parented by launchd. Vendor/shell
children and unrelated helpers are excluded. Shared responsible ancestors cannot
prove ownership: when a direct executable launch inherits a terminal's
responsibility and a reparented helper has that same ancestor, collection refuses
with unresolved ownership rather than counting another App's helpers. A missing
platform symbol also refuses. Retain that failed round; repair an unsupported
host association in a scoped observer Issue rather than using sudo or guessing.
Absent helper roles have explicit inventory evidence; PID loss/reuse or changed
membership invalidates the observation. Each top block also checks the complete
WebKit start-identity inventory, so a helper born during sampling cannot be hidden
by the fixed PID selection; any change, including an unrelated helper, conservatively
invalidates the phase and retains the inventory.

Recipe build failures retain command traces, stdout/stderr, actual build status
and an exit-2 report under `target/perf-idle-build.XXXXXX/`.
Each attempt needs a fresh destination, for example
`--out target/perf-idle-round-2.json`. Never delete or overwrite a failed round.
The default report is `target/perf-idle.json`; its exclusive sibling directory
`target/perf-idle.evidence/` holds:

| Raw evidence | Meaning |
|---|---|
| `host.json`, `command-NNNN.{json,stdout,stderr}` | Declared settings; exact command/args, monotonic acquisition start/end, actual status or spawn/deadline error, unmodified output |
| `app-idle.jsonl`, App/Daemon stdout/stderr, `lifecycle.json` | #3862's sequenced native/application/webview records, completion checkpoint and run-owned cleanup outcome |
| `fake-launches.jsonl`, `setup-COUNT-TERMINAL.json` | Fake launch evidence and pre-sample Terminal setup output (including blinking-block cursor sequence) |
| `inventory-N.json` | Complete process inventory, starts and responsibility results; excluded PIDs retained |
| `COUNT-STATE-top.{json,jsonl,events.jsonl,stderr}` | Exact delta-mode argv/status, each raw line with observer receipt time, sequenced Daemon events and stderr |
| `COUNT-STATE-timing.json`, `COUNT-STATE.json`, output reads | Stable interval bounds, measured phase and output cursors; footprint commands have per-PID acquisition bounds |

Observer time is monotonic seconds from before App launch. Producer `at_us` and
renderer `at_ms` have separate origins; the first App receipt bounds the native
origin and renderer time is bounded by launch and receipt. Any invalid event whose
possible time overlaps the stable interval invalidates it, even if delivered
only after unhide. No convenient endpoint can erase a transient change.

Stdout and the JSON report retain all six phase slots, values, raw paths, limits,
source commit, executable SHA256 hashes, release/host/tool facts and every failure.
Incomplete or invalid observations take exit 2 precedence over numeric misses,
which remain listed. Valid unfocused/hidden phases require tree CPU strictly below
0.5% of one core and each PID at most one idle wake-up/s. Focused figures have no
invented numeric ceiling. Paired states report ten/one ledger bytes and
`(ten - one) / 9`, including negative results. Provisional memory aims are strictly
below 300,000,000 ten-Agent bytes and 10,000,000 extra bytes per Agent in every
state; a valid miss exits 1 and never rewrites a budget. Numeric success exits 0
with native validation/calibration explicitly pending.

[Mac measurement #3939](https://github.com/saadshahd/roundup/issues/3939)
requires the same-run, same-PID Activity Monitor
Memory and Energy cross-check with units, refresh intervals and timestamps;
explain rounding/timing differences, and leave unexplained disagreement incomplete.
Energy Impact is neither CPU percentage nor wake-up count. Use Web Inspector
Timelines or Instruments with cursor enabled/disabled to attribute focused wakes.
Retain all six release reports and repeats, then confirm or reset the initial
memory aims here with justification. File measured repairs in their owning
modules with same-observer/same-Mac before/after evidence; #3802 consumes these
measurements and this observer selects no allocator.

Release profile conclusions remain in [the release size report](release-size.md). Raw code-generation measurements lived in the producing CI artifact.

### Terminal readiness repair and U3800 Mac handoff (#3841)

The [previous Mac attempt](https://github.com/saadshahd/roundup/pull/3772#issuecomment-6390588594) produced four
exit-2 observations: three setup failures and one reverted diagnostic. No drag setup/actions, three-pair comparison or App
compatibility qualification completed. Those failures remain evidence; readiness fixtures supply no native timing pass.

`terminalReady` now owns Workstream creation → Agent input → one shell-open → shell input → complete shell readiness.
Keystroke and all frame workloads, including the native compatibility probe, call it; idle observation drives no Terminal.
The selected bubble supplies the shell id. Parsed output and retained `terminal.read` independently recognize complete lines,
so a late screen snapshot need not contain `ready`. Agent output and live/read overlap cannot select another report target.
Each setup step retains its 10 s bound; missing readiness performs no measurement. Without a report target, the failed step
rejects rather than replacing it with a generic reporting error; collection still exits 2 with raw output and launch logs.
R3841 fixtures cover delayed Agent input at both entry points, both readiness orders, paginated retained output, shell identity
and missing Agent/input/line. The unique R20 split/parsed-output and key-routing proofs remain. They replace the duplicated
`u3010e_the_report_target_is_the_terminal_that_printed_ready` proof. P9's observer remains the fake-vendor sentinel; no Model
turn, production Terminal/drag behavior, build opt-in, isolation, timing budget or collection bound changes.

Mac request: qualify the current #3772 candidate below, superseding the earlier **unmeasured** `3e6a9bd91` attempt. Use the
same M4 Max, dense drag fixture, 64 KiB/s stream, fixed display refresh, AC/Low Power Mode off and load policy from the
[native runbook](motion-native-runbook.md). Keep the screen awake/uncovered and stop builds before sampling. Posting CGEvents
is already authorized on this Mac; use them to perform sibling, nested, outdent and Escape actions, retaining counts and outcomes.

| Identity | Full SHA |
|---|---|
| Base source (#3772's merged-main parent) | `eba487ebb5b7bfbc340669e845e9c80c523be45f` |
| Candidate source (#3772 head) | `44e5f4051b08ba1cd939f2b6b5a82ab1d0144209` |
| Readiness observer revision | `4fefd22a8426df1be74618fc01a5955714d5869b` |

From a repository containing these commits, prepare fresh, separate checkouts. The frame driver copied to base is measurement
setup/action accounting only; never copy candidate production drag files. Retain that transfer separately from readiness:

```sh
base=eba487ebb5b7bfbc340669e845e9c80c523be45f
head=44e5f4051b08ba1cd939f2b6b5a82ab1d0144209
repair=4fefd22a8426df1be74618fc01a5955714d5869b
qualification=$(mktemp -d /tmp/roundup-u3800.XXXXXX)
git worktree add --detach "$qualification/base" "$base"
git worktree add --detach "$qualification/head" "$head"
git show "$head":apps/desktop/src/perf/frame_run.ts > "$qualification/base/apps/desktop/src/perf/frame_run.ts"
git -C "$qualification/base" diff -- apps/desktop/src/perf/frame_run.ts > "$qualification/base-driver.patch"
git diff "$repair~2" "$repair" -- apps/desktop/src/perf/run.ts apps/desktop/src/perf/frame_run.ts > "$qualification/readiness.patch"
for side in base head; do
  git -C "$qualification/$side" apply --check "$qualification/readiness.patch"
  git -C "$qualification/$side" apply "$qualification/readiness.patch"
  (cd "$qualification/$side" && pnpm install --frozen-lockfile)
done
```

Linux verified the patch applies to both sources and yields identical observer files. Readiness patch SHA256:
`65c8dd82ff042e72b0837dbe83d81bbf3e82a648a5f85ab2642985586877c124`.
Both checkouts' `run.ts` SHA256 is `17db62ae0c3735553c1b5dc0d7b9efc7d3f556c612dd4c24629c2731f8343873`;
`frame_run.ts` is `017cae7dee289546cf8a1ee110ff6b988fde3edb70b938dc12f528de6c9c4d30`.
Record source SHAs **plus these patches**, dirty status, toolchain/OS/WebKit, display/power/load and executable hashes.

Build each checkout once with `ROUNDUP_ALLOW_WINDOW=1 just perf-frames drag`; retain these calibration attempts too.
Then stop builds and run three alternating base/head pairs. In each checkout, for each uniquely named attempt:
`ROUNDUP_ALLOW_WINDOW=1 target/release/perf-keystroke --frames --out target/u3800-pair-1-base.json` (substitute pair/side).
This uses the exact build from `just perf-frames drag` without rebuilding during sampling. Keep 10 s warmup, 60 s sample,
30 s idle and existing action cadence/bounds. Retain every report, evidence directory, command, stdout/stderr, exit and repeat.
Missing setup or completed native actions invalidates the sample. Compare scheduling p95 ≤1.5P, p99 ≤3P, >1.5P rate ≤5%,
max ≤50 ms and head/base regression ≤10%. A measured miss fails (1); absent/invalid stages remain incomplete (2).
Do not substitute scheduling for presentation; retain native stage evidence per the runbook or mark it unmeasured.

For actual App compatibility, build the candidate checkout **without perf flags** into a separate target/dist:

```sh
cd "$qualification/head"
pnpm --filter desktop exec vite build --outDir "$PWD/target/u3800-app-dist" --emptyOutDir
TAURI_CONFIG=$(jq -nc --arg dist "$PWD/target/u3800-app-dist" '{build:{frontendDist:$dist}}') \
  cargo build --release -p desktop -p rupd -p rup --features desktop/custom-protocol --target-dir target/u3800-app
mkdir -p "$qualification/app-data" "$qualification/project"
ROUNDUP_DATA_DIR="$qualification/app-data" ROUNDUP_CLAUDE_BIN="$PWD/crates/rup/tests/e2e/fake_claude.py" \
  target/u3800-app/release/roundup "$qualification/project"
```

Use only this temporary Project/fake vendor. Keep Tauri file-drop enabled. In the actual App, test Rail, Todo and Pad drag,
nested drop, Escape, travel <4 px (click), keyboard reorder and two real files dropped into a Terminal. Record resulting
order/parent, commit counts, focus, click behavior and identical ordered absolute paths delivered once, with no row reorder
from the file drop. This requests no repeat of the separate Pragmatic probe. A compatibility failure fails the candidate;
missing observations leave qualification incomplete. Quit only this App and retain owned-child cleanup evidence.
Publish returned results to #3772, its drag work Issue #3540 and #3841; leave failures and unmeasured stages visible.

### Full-chain flood recorder

`ROUNDUP_ALLOW_WINDOW=1 just perf-keystroke --flood --out target/perf-keystroke-flood.json`
selects a separate, App-opened, run-owned `/usr/bin/yes roundup-flood` Terminal
beside the same 1000-key full-chain observer. The default remains idle typing.
Reports retain the flood Terminal's visible/folded state, raw byte offsets,
measured output rate and every run's diagnostics. Missing, exited or silent
producers and build/runner workload mismatches invalidate the observation.
One sample a second is taken beside the typing, never two at once and never
between two keys. A producer is silent when a sample asked for 500 ms or more
after an earlier one answered counts no new bytes.
See [workload conditions and retained evidence](perf-keystroke-attribution.md#full-chain-output-flood-r20r21-recorder).

The no-window implementation does not measure or repair #3550's 129–136 ms
flood slowdown. Its native flood observation follows this implementation's
merge; the valid quiet idle baseline above cannot choose that repair.

## Plugin materialization check for #4196

The reported plugin miss was not reproduced by the permitted current-main R16 pair on 2026-10-26. `just perf` exited 0: every metric passed, no comparisons were skipped, and both eleven-Daemon invocations used 1000 calls. The raw report lived in the producing CI artifact. This is a same-job comparison on `linux-8573c`, not a new 7763 calibration or a claim about the earlier VM. No implementation repair is indicated by this pair. Plugin materialization: base 7.583291 ms; head 7.519237 ms; paired ceiling 8.3426201 ms; absolute limit 300 ms.
Both immutable references are `6deddee2bf2ac2e18973dacbb80225d6be84266b` (current main and its merge base at invocation), built separately with Rust 1.99.0 and the unchanged locked release settings. Host `runnervmtai0g`, boot `75d56492-f160-4056-8ff2-2e813bf4296d`, session `40298544515/1/build`: Ubuntu 24.04, Intel 8573C, four online/available CPUs and affinity `0-3`. Base/head median loads were 3.77 and 2.91 on four CPUs. The common observer SHA-256 is `01d2b1ffc5443e1d36b590bacd225b26f676f888c7ab1c35f55fa4f8293aac15`; Daemon, CLI and sidecar hashes match across the two isolated builds. All hashes, samples, verdicts and commands are in the report. The 7763 baseline 11.940635 ms, stored ceiling 13.1356985 ms, 300 ms limit and every other budget remain unchanged.
Raw evidence: [Builder 40298544515](https://github.com/saadshahd/roundup/actions/runs/40298544515), job `build #4196 / build`, artifact `answer-4196` (publication follows the run). Its `perf-4196.tar.gz` has SHA-256 `9bc32eb651d921fc0e89e9d5028dc2c9ec0aa9422d7c96aa67839dd5a97a679d`; its README and SHA256SUMS enumerate the original output, command/build logs, observer metadata, both invocation reports, all startup logs and actual exits. No failed observation was discarded.
Validation: `pnpm install`, `just lint-web`, `just lint-rust` and `cargo nextest run -p agents --test plugins` exited 0. All six ordinary Q11 tests passed; the existing real-Claude test remains ignored because it requires `ROUNDUP_CLAUDE`. No plugin bytes, modes, registration, validation or launch code changed.

## R4229 startup headroom

Clean paired builds on Linux x86_64 (`runnervmtai0g`), Node v22.23.3/pnpm 10.14.0: base `6e9f5726170682e3dd94da2464f9ac122c240447` = **437,808 gzip bytes** (1,388,635 raw); implementation `098a15ab4f45d0f8f77325f70e4c34be54f2292f` = **422,146 gzip bytes** (1,329,400 raw), saving **15,662 bytes**. Both checkers exit 0 against the unchanged 437,814 ceiling. Later test/evidence commits change no production input.

Measured moves: ImportPanel alone grew the closure by 1,491 to 439,299 (checker exit 1), so it was discarded. Deferring OrderDrawer at its three production callers saved 15,662 relative to base; a clean committed-head rebuild reproduced 422,146. Solid's existing `lazy` and native dynamic imports defer the Order editor and progress view until shown. Shared chunks remain counted: `index-BIzfQbNs.js`, `copy-CGbSrKPM.js`, `ReservedLine-BMsOCD5R.js`, `floating-ui.dom-vtOd0C_f.js` (all under `assets/`). No budget, observer, compression, dependency or bundler configuration changed; drag remains eager and Terminal remains lazy.

Reproduce in separate base/head worktrees with identical environment: `pnpm install --frozen-lockfile`; remove each `apps/desktop/dist`; `pnpm --filter desktop build`; `pnpm --filter desktop run check:startup`. Each install/build exits 0. Raw reports for every attempt, logs, commands, observer hashes and final revision metadata: [Builder 40319239117](https://github.com/saadshahd/roundup/actions/runs/40319239117), job `build #4229 / build`, artifact `answer-4229`, `r4229-measurements.tar.gz` SHA-256 `d1685adf27de76673d61c3a2ff01e84fdd637333d1f6e0df1d61a2fff82f1eb1` and directory `r4229` (published after this run). Existing affected behavior observers, R3800 startup tests and rendered Order/progress observers cover first opening, editing, recovery, dismissal and focus; no tests are weakened or removed. All 68 Order/progress tests and the six R3800 shell tests pass. Dark 1512×950 first-open/edit/Escape observations call each opening read once; P3557c’s rendered failure/dismissal observer passes D2/D5/D6. The opt-in U3078i earlier-expansion capture times out on both base and head; its failed attempts are retained too.

## R20 recorder startup isolation (2026-10-28)

The Mac flood observation at `684ab62c22db8b526873217dc5702f7e4d2112c9`
exited 2 on all three runs: the App exited 0 before opening its Daemon socket,
with empty stdout/stderr. The machine was an M4 Max, 16 cores, macOS 26.0.1,
AC power, Low Power Mode off, unlocked, load/CPU ≤ 0.33. The full failed
reports and commands remain in [#3550](https://github.com/saadshahd/roundup/issues/3550#issuecomment-6477777448).

The native single-instance plugin is an early exit-0 path: it forwards launches
using a socket derived from the Tauri identifier, before Project setup. The
perf data-directory override previously kept the installed App's identifier.
`Config::context` now scopes that identifier to the absolute overridden data
directory, using a bounded standard-library hash suffix. Different profile paths receive distinct derived identities; reopening the
same profile in this build retains its identity. The normal App with no data override retains its identity.
`r20_perf_profile_does_not_share_the_installed_apps_singleton` reproduces the
shared identity before this repair and checks isolation afterward, without
starting an App, Daemon, browser or window.

This removes a concrete collision path, not proof of which process answered
the socket on that Mac. After this repair merges, one invocation of
`ROUNDUP_ALLOW_WINDOW=1 just perf-keystroke --flood --out target/perf-keystroke-flood.json`
on the quiet Mac decides whether startup now reaches the flood/hop report.
Retain all three reports, exit code, logs and machine/power/load evidence.
No new latency measurement, dominant-hop choice or R21 pass is claimed here;
the full acceptance remains open on #3550.

## R20/R21 flood duplicates and scheduling (2026-10-29)

The [retained Mac baseline and repair limits](perf-keystroke-attribution.md#flood-duplicates-and-scheduling-repair-2026-10-29)
record `04bafbf18`'s 43–45 ms p95, zero drops and three invalid duplicate-sample
verdicts. The recorder now permits repeated observations with growth across
the window. Output delivery yields in Rust, and live xterm parsing takes one
8 KiB chunk at a time. No after-repair Mac distribution or <16 ms claim exists
yet; #3550 remains open for the same three-run flood observation and full acceptance.

## Switcher-open and switch budgets (SP1 to SP8, #5248)

Two budgets on macOS, key press to DOM, measured in the real App's webview by `just perf-keystroke` (SP4) and held in `crates/perf/keystroke-budgets.json` (SP5), not in `budgets.json` (R7): the Switcher opens in under 80 ms p95 (`switcher_open_p95_ms`) and switching to another Agent or Terminal takes under 32 ms p95 (`switch_p95_ms`). AGENTS.md rule 7 is unchanged. Outside evidence, not a baseline: the owner measured Rex on the Mac, a palette open in 66 ms and a tab switch in 17 to 23 ms.

The runner (`judge_switch`, `crates/perf/src/webview.rs`) takes `switcher_open_p95_ms` and `switch_p95_ms` from the report's PERF line, each with `{n, dropped}` under `switcher_open` and `switch`. A report with the webview's error, a mean frame time above 25 ms, a missing metric or more than 5% of either kind dropped exits 2; each metric is the median over `--runs`; one over its limit exits 1 naming it, its value and its limit, and one more than 10% over a macOS baseline exits 1 naming the baseline. Neither metric has a baseline until a recorded Mac run adds one (SP5).

What CI checks (SP8): the probe is absent from a normal build, the marks record the specified intervals under a fake clock, and the budget file and runner refusals hold. What only a Mac gives (SP7): the 80 ms and 32 ms readings. `just perf-keystroke` drives the open and switch workloads (SP4) in the idle run and judges both metrics with `judge_switch`. Implementation order was #5249 (App marks), #5315 (the SP4 driver), then #5250 (limits); a baseline is added after the first recorded Mac run, and the 10% regression test then applies.

## R5594 startup headroom

Paired clean builds on Linux x86_64 `roundup-ci-125077128093`, Node v22.23.4 and pnpm 10.14.0:

| Revision | Raw bytes | Gzip bytes | Checker exit |
|---|---:|---:|---:|
| B `dfa45945e9e1b58b897dc2f2842bffe9e01ebab1` | 1,369,334 | 435,692 | 0 |
| Production H `91752158362e6213cf3e74d41028949689549090` | 1,278,942 | 411,947 | 0 |

The reduction is **23,745 gzip bytes**, exceeding 16,384 by 7,361. Headroom is **25,867 bytes** under the unchanged 437,814 ceiling. The refreshed pair follows conflict-free merges of main's evidence cleanup #5484 and #5576, which repairs CI's stale fixed-length MCP test array by deriving tools from declarations. The original pair (`861f61d3deb197c958b64fa17e1dc97b553f4071` / `fb045482a78356da9a3a4b5c2bb558037715f6d9`) and earlier attribution at `4433b54af` reproduce 435,692 → 411,916. The fix also directly loads Todo creation during recovery, removing its remaining registration dependency; this adds 31 gzip bytes. Later commits change only this evidence. No dependency, bundler, counting, compression or budget configuration changes.

Before selecting deferrals, the production manifest, `.vite/modules.json` and installed visualizer attributed the largest static chunks:

| Chunk stem | Gzip bytes | Contents keeping it eager |
|---|---:|---|
| index | 141,412 | App, settings editor/Select, Rail, changed-file views, Capture |
| BulkDelete | 65,107 | Pad editor, ItemDrawer, TreeView, Editable, eager dnd-kit |
| shownTodos | 42,194 | Todo editor, metadata, comments, refs, pickers, Combobox |
| drawer | 39,200 | Drawer state, Dialog, focus/keys, Tooltip, ReservedLine |
| APQX6POG | 24,990 | motion-dom/motion-utils |
| CopyButton | 23,089 | connected Project state, events, Rail state, clipboard |
| preferences | 19,572 | Tauri, storage, contract discovery, preferences |
| scrollHover | 18,563 | OverlayScrollbars and styles, Terminal links |

Static paths included App → TodoHost/PadHost, Switcher → those editors, Inbox → TodoHost, toast watch → both editors, TodoRefs → PadHost, and DraftRecovery → PadDrawer. Native Solid `lazy`/dynamic imports now cut those paths. Recovery loads TodoDrawer and Todos directly instead of depending on eager module-registration side effects. The unused editor registry is removed. Shelf editors were already behind the Shelf's dynamic modules. Drag and shared infrastructure remain eager; Terminal remains lazy. No new loading/failure presentation is introduced.

| Attempt | Gzip total | Reduction from B | Disposition |
|---|---:|---:|---|
| Settings editor | 428,642 | 7,050 | Discarded |
| Settings + changed-file tree/diff + note split | 422,364 | 13,328 | Discarded; note recovery mounted immediately |
| Above + Pad editor | 418,400 | 17,292 | Discarded |
| Settings + changed-file tree/diff + Pad, notes eager | 422,580 | 13,112 | Discarded |
| Above + Todo editor | 400,525 | 35,167 | Discarded in favor of smaller scope |
| Todo + Pad only, before final recovery cleanup | 411,924 | 23,768 | Superseded |
| Todo + Pad only, existing Todo recovery direct | 411,916 | 23,776 | Superseded |
| Above + new Todo recovery direct | 411,947 | 23,745 | Selected |

All measurement commands above exited 0. Experiments also exposed a settings Suspense regression and changed-file observer failures; those production changes were discarded. The optional Todo failure capture used a checkbox selector retired on main; its selector now follows the existing metadata checkbox, preserving the same actions and assertions. No test was removed or weakened.

Reproduce B and H in separate worktrees with their locked dependencies: `pnpm install --frozen-lockfile`; delete each `apps/desktop/dist`; `pnpm --filter desktop build`; `pnpm --filter desktop run check:startup`. Install/build/check all exit 0 for the final pair. Both use B's identical observer (SHA-256 `f003a907a3aa4508fbbc34425fa28f41231c757fdfffff14aafb9351419042f4`) and ceiling file (`cc4385480a849659725f4019cf58b40e26f9546c3b79d0e81fda7271089be49c`).

Raw commands, exit codes, counted-file reports, module attribution, visualizer output, failed attempts and validation logs are retained in [Builder 41378367430](https://github.com/saadshahd/roundup/actions/runs/41378367430), artifact `answer-5594`, directory `r5594`. Existing Pad/focus/keyboard/Switcher/toast observers pass 173 tests; Todo/recovery observers pass 96; the final Todo/ref/recovery/R3800 shell/lazy-Terminal group passes 45, and startup-checker tests pass 3. Dark 1512×950 `U3760` captures pass D2/D5/D6; Todo and Pad failure visibility and clearing pass the rendered P3557c observers, with D2/D5/D6 passing in every retained dark editor/failure capture. Full required CI lanes remain the merge gate.

The fix-run pair above was rebuilt in fresh worktrees after merging #5576; its raw checker reports and exact commands are retained in [PR #5599](https://github.com/saadshahd/roundup/pull/5599). Earlier module attribution and rendered evidence remain in the original artifact.

The existing `u3021c_open_restores_exact_revision_without_rpc_todos_creation` assertion failed before the new-Todo recovery repair (exit 1): Open found no field containing the exact draft. No test was changed or removed. Its full App recovery file and Todo creation file now pass all 34 tests (exit 0); the focused editor/reference/focus/startup group passes 44 (exit 0). MCP test compilation passes `cargo clippy -p rup --test mcp -- -D warnings` (exit 0).

## R3800 startup headroom after #6160

Main reached 439,961 gzip bytes (1,354,353 raw) against the 439,900 ceiling, 61 over. Deferring the Settings page's heavy controls with the existing `Deferred` helper gives **435,380 gzip bytes** (1,336,627 raw), saving **4,581 bytes** and leaving 4,520 under the ceiling (macOS build, `pnpm --filter desktop build && pnpm --filter desktop check:startup`).

Moved out of the entry: `ui/SegmentGroup` with Ark's segment-group and radio-group machine (four Settings rows), `settings/ShortcutSetting`, `settings/NamingSettings` and `settings/SkillSetting`, now loaded when the Settings page shows one of them. `Switch`, `Select` and `Combobox` stay eager (other eager surfaces use them). The `Deferred` loading line shows while a chunk loads; the Settings tests wait for it to clear. No budget, observer, compression, dependency or bundler configuration changed.

## herdr-core arm (MC11)

`perf-herdr` measures the same three rule 7 rows with the Terminals hosted by a local herdr-core: `cold_start_ms` (spawn of the core to the first echoed byte of a Terminal), `write_to_output_p95_ms` (200 one-byte DATA frames in, echoed DATA frame out, over the attach stream) and `rss_extra_mb` (growth of the core's process tree plus this client with ten attached Terminals; the herdr processes count toward the 150 MB). The core starts from `env -i` (MC16) with a scratch `HOME` that `perf-herdr` makes and removes, so the caller's herdr-core state and config are untouched. The core's pid comes from its `server.status` answer, because on macOS `serve` hands the core to a launchd job and exits; the RSS tree starts at that pid, and each run stops the core, its holder and Terminals and waits for them to exit, also on failure. It reports the median of 11 fresh cores, writes `target/perf-herdr.json` and exits 1 on a limit miss, 2 on a harness failure. Run on this Mac beside `just perf`, which stays the PTY arm:

```
cargo build --release -p perf
./target/release/perf-herdr --core <path to herdr-core> --serve "<args that serve>"
```

Recorded numbers (Mac, 16 CPUs, 2026-11-08, median of 11 fresh Daemons or cores per arm; herdr-core hc 0.1.18; #6713):

| rule 7 row | PTY arm | herdr arm | limit |
|---|---|---|---|
| cold start (ms) | 13.1 | 121.9 | 300 |
| keystroke write→output p95 (ms) | 0.055 | 0.143 | 16 |
| 10 idle Terminals, extra RSS (MB) | 3.5 | 15.25 | 150 |

herdr-core passes all three limits. The owner decided on 2026-11-08 that rule 7 means the limits, so the ×2.6 to ×9.3 rise against the PTY arm does not keep the PTY path. No Terminal is switched here and no budget changes.

## C9e desktop dist trim (2026-11-15)

Linux x86_64, clean `pnpm --filter desktop build`, `python3 tools/release/check.py dist apps/desktop/dist`:

| Revision | Bytes | Files | Checker |
|---|---:|---:|---|
| B `7ec8f3409` (main) | 17,994,270 | 461 | passed |
| H (this PR) | 15,761,506 | 348 | passed, 17,000,000 or fewer |

| Cut | Delta | Disposition |
|---|---:|---|
| One Mermaid copy: `@excalidraw/mermaid-to-excalidraw>mermaid` overridden to 12.1.0 (it pinned 11.17.2, so 65 chunks, 1,525,137 bytes, shipped a second set of every diagram) | -2,232,764 | Selected |
| Source maps | 0 | None emitted |
| `.vite/manifest.json` and `modules.json` (468 KB) | not cut | C9d's check and R3800 read them |

`tools/release/inventory.json` drops the 66 `mermaid@11.17.2` module entries and `check.py modules` still passes. Every diagram kind, Excalidraw's Mermaid import, the language chunks and the fonts stay; the Mermaid and Drawing Pad tests pass (24).

## RA5: rust-analyzer on this repo (call paths for Rust)

RA6 (#7803) re-measured on a populated registry (`cargo fetch` online first, then offline, 1.2 GB registry). Host: 4-core Intel Xeon 6975P-C, 15 GB, Linux, rust-analyzer 1.99.0 (b940084 2026-09-28), cargo 1.99.0, cargo jobs default (4), no `nice`. One `prepareCallHierarchy`, `outgoingCalls` and `incomingCalls` on `Git::compare_file`, a fresh `CARGO_TARGET_DIR` per row, `cargo.extraArgs` of `--offline --locked`, check on save and cache priming off. Peak is the server's `VmHWM` (its cargo and proc-macro children are not in it). One attempt per row.

| Tree | Settings | Ready | First answer | Peak RSS (server) | Target dir |
|---|---|---:|---:|---:|---:|
| Old (`77d7a060f^`) | `main`'s (build scripts and proc macros on) | 68.2 s | 79.1 s | 2068 MiB | 875 MiB |
| New (`77d7a060f`) | `main`'s | 115.6 s | 129.5 s | 2089 MiB | 876 MiB |
| New | lean (build scripts and proc macros off) | 1.3 s | 8.7 s | 1841 MiB | none |

Incoming calls took under 0.1 s in every row. The coordinator's Mac, 16 cores (Issue #7803): 76.6 s to ready cold, 4.35 s warm, 2.51 s and 6.8 s to the first answer lean; the shapes agree.

Observation record: through the Daemon's `Git::call_paths` (lean, `Git`'s default) on this host, a populated registry and the real rust-analyzer, over three recorded diffs, each a worktree at the commit with `main` at its merge base. Each answered `done` with `unresolved: ["macroGenerated"]`, and a `cargo build -p contracts --offline --locked` in the same worktree (its own `CARGO_TARGET_DIR`) finished (exit 0, 16 to 17 s) while the trace ran. The first two diffs share a merge base, whose old side was cached by the first trace.

| Diff | Merge base | Trace time | Symbols | Calls the server returned, against `git diff` |
|---|---|---:|---:|---|
| `77d7a060f` (2 files) | `ad346f466` | 24.7 s (both sides cold) | 7 | `fill_blobs` gains `hash_link` and `hash_path` as added callees; each new method has `output` (added) and `fill_blobs` as its caller; `+hash_path`, `+hash_link` and the `fill_blobs` calls to them are the diff's lines |
| `a2e108f76` (2 files) | `ad346f466` | 47.6 s (new side cold) | 24 | `trace_started`, `flows_for` and `Tracing`'s `drop` listed as added with their callers (`call_paths`, the two `rb9_` tests); `traced` listed with `key` and `clone` changed, as the diff changes its signature and body |
| `fe7d23d30` (3 files) | `ec9363bca` | 22.3 s (both sides cold) | 3 | `request`, `trace` and `launch` changed, each with the callees and the unchanged callers the diff leaves in place; the diff's one-line `message` read in `lsp.rs` sits inside `request` |

The caller behind `agents_methods!` / `dispatch_methods!` (macro_rules) is not found, as on the Mac. The earlier attempt answered every symbol `callable: false`, because `lsp.rs` sent `prepareCallHierarchy` right after `initialize`; the client now waits for `experimental/serverStatus` with `quiescent: true` (`ra6_a_rust_trace_waits_for_the_server_to_report_quiescent`), and the same diffs answer with real calls.

Dispositions, against the 20% rule:

| Lever | Cut | Disposition |
|---|---:|---|
| Lean options | time to first answer 129.5 to 8.7 s (93%), cold start 115.6 to 1.3 s; RSS 2089 to 1841 MiB (12%) | Kept (time over 20%): Rust traces run lean and the reply names `unresolved: ["macroGenerated"]`; `Git`'s default is now lean on, outgoing off (#7824); the RA4 lever test reads its plain reply with both off |
| Outgoing calls only | none (incoming under 0.1 s) | Not kept |
| Old side cached by commit | export cached since CP6 | Kept |
| Answers cache (RA6 of #7682) | old side's cold start: 68.2 s to ready with `main`'s settings (10 s or more), 8.7 s lean (under 10 s) | Returns for `main`'s settings and stays deleted with lean on; it is not built now, and `scenarios/call-paths-rust.md` says it returns while lean is off, which `Git` no longer is by default |
| Limit | Rust 120 s | Kept: two never-traced commits take about 79 s + 130 s with `main`'s settings (over 120 s; the rule's 2 x 130 s = 260 s would apply there), and 24.7 s lean (measured through the Daemon, both sides cold), so it holds with lean on, which is `Git`'s default now (#7824) |

Trigger: Rust traces only when the user clicks Trace (#7683, decision 7), so these costs land on a click, never on opening the view.

## Opening Changes: `agent.changedFiles` and the first `agent.compareFile` (U7960c, #7960)

The open budget: list plus first file diff take at most half of the time `main` took on the same change on the same machine. Measured by the ignored test `u7960c_measure_open` (`cargo nextest run -p agents u7960c --run-ignored all --no-capture`) on a change of 30 files (modified, deleted, renamed, added, untracked), median of 5 runs, the Daemon's own `Git` calls.

| Machine | Reading | `changedFiles` | first `compareFile` | Sum |
|---|---|---|---|---|
| Linux CI runner | before (`main`, 3 diffs, base per call) | 11.7 ms | 8.1 ms | 19.8 ms |
| Linux CI runner | after (1 diff, cached base) | 7.2 ms | 6.9 ms | 14.1 ms |
| Owner's Mac, 31 files | before, measured by the owner | 340–450 ms | 270–400 ms | 610–850 ms |
| Owner's Mac, 31 files | after | not yet measured | not yet measured | budget: at most 305–425 ms |

The Linux runner spawns a process in about 1 ms, so the cut there (29%) understates the Mac's, where each `git` run costs 40–90 ms: the list drops from 8 runs to 6 (the two ref reads, the one diff, `ls-files`, `hash-object`) and a repeat `compareFile` from 8 to 6 and no `merge-base`. The Mac reading is the owner's to take on this branch with the same test.

## R8935d page start and first opens (web harness on CI)

`apps/desktop/src/perf/r8935d_start_browser.test.ts` builds the harness page, serves it and drives it in Playwright's Chromium with the fake Daemon (`src/perf/startRun.ts`, judged by `src/perf/startMeasure.ts`). Per page start it records the time to the first `.rail-row` and, once the page is idle, the click-to-first-layout of one Pad, Todo or Changes open; the Rail row is judged on its median and each open on its p95. The test builds the merge-base's harness (`BASE`, the main-side parent of the tested merge in CI, else `git merge-base origin/main HEAD`) beside head's and interleaves their page starts, 20 each with the order swapped on every load,, in one job; a stage fails when head's reading (the median for the Rail row, the p95 for an open) is more than 10% slower than the merge-base's, the same-job pair of this table's `Regression above 10% fails` row, so runner speed cancels. The target stays 300 ms for the first Rail row and 16 ms p95 for each open; the report lists every stage over it under `overTarget`. #8935 works toward the Rail row, #9119 toward the three opens. A stage with no reading is exit 2 (`scenarios/perf.md` R7). The report is written to `target/start-measure.json`. The Mac window timing is no CI gate.

`entryGzipBytes` in `apps/desktop/scripts/budgets/startup.json` is 627452 (lowered from 705000 once the first-load cuts merged: `main` measured 597573 gzip bytes (1660105 raw), plus 5%; earlier raised from 700000 when the Settings page hints joined the entry, which measured 701000 gzip bytes against `main` at 699890; earlier raised from 699000 when hum's flow panel joined the entry, which measured 699349 gzip bytes; earlier raised from 696572 when the All extensions page and its install controls joined the entry, which measured 697793 gzip bytes against `main` at 696439): the entry graph of `pnpm --filter desktop build` at the #9864 head (solid-js 2.0.0, ui-sdk 0.1.0-beta.20) is 663402 gzip bytes (1918511 raw), plus 5%; `main` before it measured 645106 (1866366 raw). `check:startup` exits 0 against it.

Measured on CI (check.yml web lane, five runs of one job, 2026-12-07; for reading only, none gates): Rail row median 583 to 912 ms, Pad p95 118 to 222 ms, Todo p95 54 to 88 ms, Changes p95 344 to 562 ms. A reading from one run alone moves by 1.6 to 1.9 times between runners, which is why the gate pairs.

Recorded first-open p95 (R9307a; `check` run on `main`, [48353748469](https://github.com/saadshahd/roundup/actions/runs/48353748469), 2026-12-09, `target/start-measure.json` from the web lane's R8935d job): Pad 70.6 ms, Todo 25.9 ms, Changes 170.0 ms. The Todo reading is above the 16 ms target (`overTarget` lists `todo`), so #9230 is reopened with it (R9307b). A PR lowers the recorded Todo reading and never raises it.

Pad first open after #9353 (local headless Chromium, 1512×950, `tree-40` harness, 25 loads each, median click-to-layout): 136.5 ms before, 114.5 ms after, a cut of 16%. A Walk row builds its tooltip only once its title measures cut, which drops the PadBody render from about 54 ms to about 32 ms; the final layout still lands in the same frame. The recorded Pad p95 above is the `main` run's 84.2 ms scaled by that ratio (114.5 / 136.5), 70.6 ms; the baseline lives only in this table, as `apps/desktop/scripts/budgets/` holds no per-stage baseline file. A later `main` run's reading replaces it and a PR never raises it.

## U5984g terminal pictures on the Mac (#9372)

Measured 2026-12-10 in the Atlas helper (hidden macOS login, Apple silicon) on a debug-identifier release bundle built from `main` at `4d2e74af42` (holds #9460's asset scope and #9470's one load per placement). One zsh Terminal replayed `kitty200.bin` (5.96 MB of recorded Claude Code output: 1,360 picture sequences, 40,560 placeholder cells) with `ps` sampled every 50 ms (`sample.py`, 75 s). One run per row; no earlier `main` build was measured beside it, so the "within 10% of `main`" rows hold no reading.

| Row | Bar | Reading | Verdict |
|---|---|---|---|
| App main CPU, one Terminal, 200 pictures | ≤ 0.4 s | 0.17 s | pass (1 Terminal, not 10) |
| WebView CPU, same | ≤ 0.66 s | 1.37 s (run 1, replay into a Terminal opened 20 s before), 0.87 s (run 2, fresh App) | over: #9497 (0.73 s at `4d2e74af42`) |
| Daemon CPU, same | ≤ 0.6 s | 0.20 s | pass |
| herdr-core (core + holder + connect) | within 10% of `main` | 0.30 s (0.16 + 0.11 + 0.03) | not compared |
| WebView memory after 200 pictures | ≤ +20 MB | run 1: +157 MB at once (203 → 360 MB), +157 MB after 60 s; run 2: +176 MB at once (211 → 387 MB) | over: #9496 (+177 MB at `4d2e74af42`) |
| Memory back after views close | within 10 MB | 203 → 361 MB after the Terminal was closed and the App minimised (run 1; no drop) | over: #9496 (396 → 398 MB at `4d2e74af42`) |
| Pictures drawn | all in view | 8 of 8 in the 40-row view (5 rows each), no missing-glyph box under a picture; 20 files stored | pass |
| Reopen: pictures drawn again | all in view | minimise, then reopen the Terminal tab: 8 of 8 drawn again | pass (in view; rows scrolled out not counted) |
| Keystroke echo p95 | within 10% of `main` | not measured: `just perf-keystroke` opens a window on the owner's desktop and the helper has no Rust toolchain | — |
| 10 idle Agents, pictures in view, 60 s | all < 1% CPU | 1 Terminal, 60 s after the replay: every process ≤ 0.01 s CPU | pass (1 Terminal, not 10) |
| Codex pet 60 s | flat ±10 MB, ≤ 1 MB files | not measured | — |

Re-measured 2026-12-10 in the Atlas helper on a debug-identifier bundle built from `main` at `8fd291b97b` (holds #9500 and #9502), same `kitty200.bin` replay and 50 ms `ps` sampling of the App's WebContent process. Two replays on two fresh Apps; the WebView figures above are those two readings, not a median. All 200 pictures still drew (8 of 8 in view). Closing the Terminal tab and minimising released nothing: WebContent stayed at 361 MB for 30 s. The Terminal is not the holder, so the next suspect is WebKit's image cache (#9496).

Mac run at `d3e0cab40a` (#9496): the pictures held about two thirds of the growth in WebKit Malloc, with no image or IOSurface region growing, and RSS stayed flat while the footprint fell. `pictures.ts` therefore reads each picture file once into a blob URL and revokes it when its last element leaves the viewport or the view closes, so WebKit's cache entry for the `asset:` URL is never created. Not yet re-measured on the Mac.

Re-measured 2026-12-11 in the Atlas helper on a debug-identifier bundle built from `main` at `d4cdc4a0db` (holds the revoked blob URL change of #9496: `pictures.ts` drops each picture's `src` when its last element leaves the viewport), same `kitty200.bin` replay into one zsh Terminal in a fresh App, 50 ms `ps` sampling of the WebContent process, `vmmap -summary` on the same pid. One run.

| Reading | WebContent RSS | vmmap footprint |
|---|---|---|
| Start | 205 MB | 146.9 MB |
| Peak | 348 MB (+143) | 237.3 MB (+90) |
| 5 s after the replay | 348 MB (+143) | 237.3 MB (+90) |
| 60 s after | 343 MB (+138) | 235.2 MB (+88) |
| 30 s after the Terminal tab closed and the App minimised | 345 MB (+140) | 222.9 MB (+76) |

Both U5984g memory rows still fail: +143 MB against +20 MB, and 140 MB above the start after close against 10 MB, on RSS and on the footprint (+90 and +76 MB). #9496 stays open.

After that run `pictures.ts` loads no picture while a stream of writes is running: its reconcile releases rows that left the viewport but draws a row only once the writes settle, so a replay's 200 pictures no longer each load and decode in passing (peak WebKit Malloc, which RSS keeps). Re-measured below.

Re-measured 2026-12-11 in the Atlas helper on a debug-identifier bundle built from `main` at `27c6eeaca2` (holds the stream-time load suppression), same `kitty200.bin` replay into one zsh Terminal in a fresh App, 50 ms `ps` sampling of the WebContent process, `vmmap -summary` on the same pid. One run. The helper's screen was locked, so no click or key reached the App: the Terminal was opened and closed through `rup terminal open` and `rup terminal close`, and the App was not minimised.

| Reading | WebContent RSS | vmmap footprint |
|---|---|---|
| Start | 218 MB | 224.6 MB |
| Peak | 370 MB (+152) | 356.5 MB (+132) (vmmap peak 402.4 MB) |
| 5 s after the replay | 370 MB (+152) | 356.5 MB (+132) |
| 60 s after | 365 MB (+147) | 356.0 MB (+131) |
| 30 s after the Terminal closed (App not minimised) | 368 MB (+150) | 323.9 MB (+99) |

Both U5984g memory rows still fail: +152 MB against +20 MB, and 150 MB (RSS) or 99 MB (footprint) above the start after close against 10 MB. The stream-time suppression moved nothing: the growth matches the `d4cdc4a0db` run (+143 MB). #9496 stays open.

Mac run at `419607ec8a` (#9590): one zsh Terminal replaying "B" (`kitty200.bin` with the pictures stripped, 753,560 bytes), WebKit Malloc and WebContent RSS, start to peak and after `rup terminal close`:

| Run | WebKit Malloc growth | RSS growth | RSS after close |
|---|---|---|---|
| Baseline (WebGL) | +82 MB | +125 MB | +129 MB |
| `SCROLLBACK_LINES = 0` | +82 MB | +125 MB | +129 MB |
| DOM renderer | +23 MB | +46 MB | +50 MB |
| Daemon only, no view | +2 MB | +2 MB | -1 MB |

The holder is the WebGL renderer: scrollback and the stream path hold nothing. `renderer.ts` now sizes the renderer's canvases and atlas page to 0×0 when it is disposed (view close, resize, Arabic fallback) and clears the texture atlas once writes stop for a second after it grew. Not yet re-measured on the Mac: both U5984g memory rows (≤ +20 MB after the replay, back within 10 MB after close) stay open on #9590 until the Atlas helper reads them.

Before (build `0887e7f1a7`, #9441): WebView CPU 0.78 s; memory +168 MB at once, +259 MB after 60 s; no picture drew; reopen 0 drawn.

U5984i, a real Claude Code 2.1.341 (signed in) in the helper's Terminal, driven by `atlas` clicks and keys:

| Check | Result |
|---|---|
| Plain click on an OSC 8 link (`https://claude.ai/settings/data-privacy-controls`) | pass: one Chrome window with one tab opened at that page |
| OSC 777 notification | pass: a finished turn printed no escape text; the tab gained a done mark |
| Keys | pass: typed prompts and Return reached Claude Code; `/exit` left it |
| Scroll | pass: the wheel scrolled Claude Code's list and showed "Jump to bottom" |
| Synchronized output | pass: a 70-line reply drew whole, no torn rows. Not compared against a `main` build side by side |

## R25 DC9841a cached_overview removal (2026-12-14)

DC9841a: R25 `just perf --runs 11` on one Mac, before and after #10140 (`cached_overview` removal).

Reference commits: before `0a3a083498` (origin/main); after = origin/main + #10140 head `1362aec4a0` merged cleanly (`da32b11855`, local, never pushed). The Issue names head `401af782a1`; the PR's later head `1362aec4a0` contains it.

**Pair 1** (before, then after; session 2026-12-14T20:04:44Z; load per CPU 0.53 before, 0.58 after; 4 regression tests skipped on each side)
**Pair 2** (after, then before, order swapped to cancel drift; session 2026-12-14T20:18:45Z; load 0.48 before, after ran compared)

| Metric (unit) | P1 before | P1 after | P1 change | P2 before | P2 after | P2 change |
| --- | --- | --- | --- | --- | --- | --- |
| panel_click_p50_ms | 0.208 | 0.234 | +12.5% | 0.215 | 0.214 | -0.5% |
| panel_click_p95_ms (limit 50) | 0.315 | 0.376 | +19.4% | 0.331 | 0.356 | +7.6% |
| rail_tree_10_p95_ms | 0.307 | 0.334 | +8.8% | 0.301 | 0.299 | -0.7% |
| rail_tree_40_p95_ms | 1.019 | 1.163 | +14.1% | 1.007 | 1.010 | +0.3% |
| ping_p95_ms | 0.034 | 0.040 | +17.6% | 0.033 | 0.032 | -3.0% |
| terminal_write_p95_ms | 0.046 | 0.052 | +13.0% | 0.045 | 0.042 | -6.7% |
| write_to_output_p95_ms | 0.133 | 0.142 | +6.8% | 0.127 | 0.121 | -4.7% |
| cold_start_ms | 158.9 | 187.0 | +17.7% | 166.3 | 168.1 | +1.1% |
| cold_plugin_materialization_ms | 84.8 | 87.2 | +2.7% | 85.1 | 88.3 | +3.7% |
| hook_loop_ms (limit 2000) | 3495 | 3917 | +12.1% | 4430 | 3996 | -9.8% |
| idle_cpu_percent (limit 1) | 0.025 | 0.025 | 0% | 0.025 | 0.025 | 0% |
| rss_extra_mb (limit 150) | 2.05 | 1.81 | -11.5% | 2.23 | 2.22 | -0.7% |
| spawn worktrees on, roundup p95 (ms, limit 300) | 526 | 531 | +1% | 490 | 643 | +31% |

- **Command:** `just perf --runs 11` under `nice`, `CARGO_BUILD_JOBS=4`, with `RUPD_CORE_SESSION`, `RUPD_SOCKET` and `ROUNDUP_DATA_DIR` unset. Exit 1 on all four runs.
- **Host:** `macos`, Apple M4 Max, 16 CPUs, macOS 26.7.3 (Darwin 25.6.0), `Saads-MacBook-Pro.local`. Worktrees `~/r25/before` and `~/r25/after`, built once each and reused for pair 2.
- **Verdict:** no stable regression. Pair 1 ran after-second under busier load and shows +9% to +19% on the Rail rows; pair 2 swaps the order and shows -7% to +8% (`panel_click_p95_ms` +7.6%, inside R13's 10% plus noise; the tool prints `ok` for it in all four runs). The ranges overlap in both pairs. The two pairs disagree in sign, so the Rail-row change is under this Mac's noise, which is not clean evidence of a gain or a loss.
- **Load:** per-CPU load 0.48 to 0.58 exceeds the 0.45 R13 cap (other Agents ran on this Mac), so `cold_start_ms`, `rail_tree_40_p95_ms`, `terminal_write_p95_ms` and `write_to_output_p95_ms` were skipped on the before sides; on the pair-2 after side they compared against a stored baseline and printed `FAIL regressed` (cold_start from 7.1, rail_tree_40 from 0.1345, terminal_write from 0.0365, write_to_output from 0.056). Those baselines are far below any value measured here on either side (rail_tree_40 1.007 before vs 1.010 after), so the fail comes from the stored baseline, not #10140. Not proven on the before side, which load skipped.
- **Fails on both sides, not caused by #10140:** `hook_loop_ms` over 2000, and spawn worktrees on roundup p95 over 300 ms (spawn median 361.0 vs 360.5 ms in pair 1, 380.0 on both sides in pair 2).
- **Not measured:** `just perf-keystroke` (opens a window; barred here). The keystroke rows of #10146 stay open for a run the user starts with `ROUNDUP_ALLOW_WINDOW=1`.

**Keystroke rows:** not measured. `just perf-keystroke` ended exit 2 on all three before-side runs (webview wrote no PERF line; load 20, 9.5, 6.4). The same table is in #10155 (Closes #10146).


## R12328 same-commit start spread

`r8935d_start_browser.test.ts` with `BASE` set to the head commit (`91bd2c5`, 40 loads per side), on a GitHub Actions runner in Builder run [51571120080](https://github.com/saadshahd/roundup/actions/runs/51571120080), 2026-12-24. Head-to-base ratio per stage, two runs (each took about 330 s):

| Stage | Run 1 | Run 2 | Lowest | Highest |
|---|---|---|---|---|
| `firstRailRow` | 1.0075 | 1.0045 | 1.0045 | 1.0075 |
| `pad` | 1.0000 | 1.0556 | 1.0000 | 1.0556 |
| `todo` | 1.0172 | 1.0723 | 1.0172 | 1.0723 |
| `changes` | 1.0168 | 0.9878 | 0.9878 | 1.0168 |

The highest, 1.0723, is `SAME_COMMIT_HIGHEST`; `r12328b_an_over_limit_stage_fails_only_when_fresh_starts_confirm_it` judges a same-commit pair at that ratio and expects exit 0. No run exceeded 1.10 or needed a repeat.

A repeat measures every over-limit stage in one pass of 20 starts a side. Cost on CI, 2026-12-24, `target/start-measure.json` phases:

| Phase | Time | Run |
|---|---|---|
| Install and both builds | 16 to 18 s | [run 51676348838](https://github.com/saadshahd/roundup/actions/runs/51676348838), [run 51679679685](https://github.com/saadshahd/roundup/actions/runs/51679679685) |
| First measure, 40 starts a side | 295 s on the slowest runner seen | [run 51676348838](https://github.com/saadshahd/roundup/actions/runs/51676348838) |
| Repeat of the first Rail row alone, 40 starts a side | 139 s | [run 51679679685](https://github.com/saadshahd/roundup/actions/runs/51679679685) |
| Repeat of Changes alone, 40 starts a side | 165 s | [run 51679679685](https://github.com/saadshahd/roundup/actions/runs/51679679685) |
| Forced repeat of all four, one pass of 20 starts a side | 151 s; 462 s with builds and first measure, exit 0 | [run 51681859052](https://github.com/saadshahd/roundup/actions/runs/51681859052) |
| First measure at 30 starts a side, then all four forced to repeat, head slowed on the first Rail row and Pad | 184 s + 125 s; 326 s with builds, exit 1 (Rail row 1.19, Pad 1.22 on repeat; Todo and Changes within) | [run 51688379853](https://github.com/saadshahd/roundup/actions/runs/51688379853) |

A start costs about 1.7 s before any surface opens, so four separate repeats cannot fit in 480 s. The first measure takes 30 starts a side, not 40, so that the slowest run with all four repeating stays within 400 s.

