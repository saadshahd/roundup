# Perf: keystroke run setup fails fast

Module: `crates/perf` (`app.rs`, `keystroke.rs`) and `apps/desktop/src/perf/run.ts`. Source: #10770 (refs #10185), a Mac `perf-keystroke` run that listed `terminals: []` for 240 s. Ids: R10770a–R10770b.

## Checks on main

1. Setup ordering and readiness: `scenarios/perf-terminal-ready.md`, R3841a–R3841d; `apps/desktop/src/perf/k2_keystrokes.test.ts`.
2. Collection failure evidence: `crates/perf/src/keystroke.rs`, `collect_report`, `u3010e_an_incomplete_report_times_out_with_its_raw_output`.
3. Short socket paths elsewhere: `crates/perf/src/launch.rs` and `crates/perf/src/herdr.rs`, which open their temporary directory in `/tmp`.

**R10770a the run's data lives in a short path.** Given a perf run on a host whose `TMPDIR` is long (macOS `/var/folders/…/T/`), when `app::run` makes its `HOME`, data and XDG directories, then they sit under a directory opened in `/tmp`, so the socket `herdr-core` builds under `$HOME` stays within the 103-byte Unix socket limit and `terminal.open` succeeds. Planned `r10770a_the_run_home_keeps_the_core_socket_path_short` asserts that, with `TMPDIR` set to a 90-byte directory, the longest socket path derived from the run's `HOME` and a `perf-<pid>` session is under 103 bytes. Policy: reuse the `/tmp` directory choice of `launch.rs` and `herdr.rs`; add no second tempdir helper.

**R10770b a failed setup reports at once.** Given the shell Terminal never appears in `terminal.list`, or `terminal.open` for the diagnostic Terminal is refused, when `SETUP_BOUND_MS` expires, then the `terminalReady` poll stops (no further `terminal.list` call), the refusal of the diagnostic open is caught, and the run writes `{"error": …}` naming the failed step, or ends with no report in `SETUP_BOUND_MS` plus the collection grace, never `RUN_BOUND`. Planned `r10770b_a_refused_setup_stops_polling_and_reports` uses fake time and a counting `terminal.list` to assert zero calls after the bound, a caught diagnostic-open rejection and one error report. The runner keeps R11's exit 2 for a missing report.

| Scripted observer result | Exit | Meaning |
| --- | ---: | --- |
| `terminal.list` empty and `terminal.open` refused (`core_closed`) at the setup bound | 2 | Setup incomplete; report or log names the failed step and the refusal |
| `herdr-core` absent from `PATH` | 2 | `core_missing`; run does not start measuring |
| Frames do not finish within `SETUP_BOUND_MS` | 2 | Observer incomplete; the webview drew too slowly or not at all |

Open question on #10770, outside these ids: WKWebView in the Atlas off-screen session does not fire 60 `requestAnimationFrame` ticks, so `frameMs()` times out. No scenario lengthens a bound or synthesizes frames to hide it.
