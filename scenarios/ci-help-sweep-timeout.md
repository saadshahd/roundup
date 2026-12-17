# The Help drift observer fits its time limit on a slow runner

Module: `apps/desktop/src/keys/` (tests only; no product behaviour changes). Terms: Help, Chord (`GLOSSARY.md`). Ids: CI10568a–CI10568b. Work order: #10568.

Scope: `apps/desktop/src/keys/u54_help.test.tsx` and the helpers it uses. No `.github/workflows/` except `check.yml`, no `.agents/`, no change to `testTimeout` in the Vitest config.

**CI10568a the drift observer costs well under its limit.** Given `u480_u54_help_stays_in_step_with_the_chords_bound_in_the_webview`, which a local run measures at 9.4 s of the 15 s `testTimeout` (open 1.1 s, the App-scope probe sweep 4.5 s, the Rail probe sweep 2.0 s, the remaining Rail-only probes 1.9 s), when it runs on a runner twice as slow as that run, then it passes: its measured local time is at most 5 s, by probing each chord press once per sweep (no probe repeated across the App, arrow-key and `⌥⌘` sweeps, no wait inside a probe that the press's own result already settles) and by splitting the Rail-only probes into their own test when one test still exceeds 5 s. Every press `boundPresses` probes today is still probed, and the assertions `bound` equals `listed`, `railPresses` equals the Rail rows and the Rail-only presses equal their rows hold unchanged; none is cut or weakened. The PR body holds the command and the before and after times (`u480_u54_help_stays_in_step_with_the_chords_bound_in_the_webview`).

**CI10568b the limit stays.** Given the Vitest config, when the PR merges, then `testTimeout` is still `15_000` and no test in `u54_help.test.tsx` sets a longer timeout (policy; review rejects a raised limit).
