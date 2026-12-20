# Perf: keystroke run setup fails fast

Module: `crates/perf` (`app.rs`, `keystroke.rs`) and `apps/desktop/src/perf/run.ts`. Source: #10770 (refs #10185), a Mac `perf-keystroke` run that listed `terminals: []` for 240 s. Ids: R10770a–R10770b, R10921a–R10921c, R11318a–R11318b.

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

## The collector finds no socket (#10921)

Source: #10921 (refs #10185), a Mac `perf-keystroke` run on a commit with #10801 that ended `the webview wrote no complete PERF line in time (terminal.list; …/roundup-69084.sock)`: `collection.json` held `connect_error: No such file or directory` and no Terminals, the App was still running, `rupd` logged that it served that socket, and `app.stdout.log` and `app.stderr.log` were empty. The socket path was 70 bytes, so R10770a does not explain it. Ids: R10921a–R10921c. The cause is open; these scenarios make the next run name it.

**R10921a the collection evidence says whether the socket exists.** Given `collect_report` cannot connect, when it writes `collection.json`, then the file records, for the socket path, whether it existed at the last attempt, the count of attempts, and the `roundup-*.sock` names found in the socket's directory, so a socket never created, a socket removed and a socket under another pid read differently. Planned `r10921a_collection_evidence_says_whether_the_socket_exists` runs `collect_report` against a path that never exists and against one a listener creates and removes, and asserts the three recorded values for each.

**R10921b the lifecycle evidence says whether the Daemon and the probe ran.** Given a perf run that ends with no report, when `app::run` writes `lifecycle.json`, then it records whether the Daemon process the App started was alive, whether the socket file existed at cleanup, and whether the webview's perf probe started, taken from a line the probe's first step writes through the App's own log (`app.stderr.log`), never a new channel or file. Planned `r10921b_lifecycle_evidence_names_the_daemon_socket_and_probe` runs `app::run` on a stub App that starts no probe and asserts `probe_started` false, then on one that logs the probe line and asserts it true. Policy: reuse `lifecycle.json` and the existing evidence directory; add no second evidence file.

**R10921c the Mac run reports.** Observer: policy, the owner's Mac (R12 holds). Given the evidence of R10921a and R10921b from a failed run, when its cause is named in a comment on #10921 and repaired in the module it names, then the default three-run `just perf-keystroke` on the repaired commit writes a `PERF` line for each run. No scenario lengthens a bound or retries the run to hide a missing socket.

| Evidence of a failed run | Cause it names |
| --- | --- |
| socket never existed, Daemon alive | the Daemon bound another path or removed it before the first attempt |
| socket existed then vanished | something removed it while the App ran |
| `roundup-<other pid>.sock` present | the observer holds a pid other than the App's |
| socket reachable, `probe_started` false | the perf build's webview never ran the probe |

## The display frames do not finish (#11318)

Source: #11318 (refs #10921), three Atlas helper runs on `main` 7b50bec9b that each ended `the display frames did not finish within 10000 ms` with `daemon_alive`, `socket_existed_at_cleanup` and `probe_started` all true; `ea5dbf92c` drew frames (`frame_ms` 8.2–8.6) in the same login. Ids: R11318a–R11318b. The cause is open; these scenarios make the next run name it. No bound is lengthened and no frame is synthesized (R10770 policy).

**R11318a a frame timeout names the frames seen and the visibility.** Given `frameMs` has seen fewer than `FRAMES` `requestAnimationFrame` ticks when `SETUP_BOUND_MS` expires, when the run writes its `{"error": …}`, then the message names the step, the count of ticks seen and `document.visibilityState`, so a hidden webview, a throttled one and a webview that drew none read differently. Planned `r11318a_a_frame_timeout_names_the_ticks_seen_and_the_visibility` uses fake time and a `requestAnimationFrame` stub that fires 3 ticks with `visibilityState` `hidden`, and asserts the rejection contains `3 of` the `FRAMES` count and `hidden`, and that a stub firing none reports `0`. The count and state are read at the bound, and `frameMs` still resolves only on `FRAMES` real ticks.

**R11318b the helper run reports.** Observer: policy, the Atlas helper login (R12 holds). Given the error of R11318a from a helper run, when its cause is named in a comment on #10921 and repaired in the module it names, then `ROUNDUP_ALLOW_WINDOW=1 ./target/release/perf-keystroke` on the repaired commit writes a `PERF` line, and three runs close #10921. A cause outside the repo (the helper's display session or the helper's own Roundup window holding the display) is named in that comment and the run's error, never worked around by a longer bound or synthesized frames.
