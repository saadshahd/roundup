# UI: the App log tells a handled failure from a bug (U8886a to U8886d)

Module: `apps/desktop` (the webview). Ids: U8886a–U8886d. Work order: [#8886](https://github.com/saadshahd/roundup/issues/8886). Extends U8004a; adds no contract, RPC method, App command or Token, and changes nothing the user sees: no new toast, banner or notice.

**U8886a a handled failure logs at warn.** Given a fake App whose `plugin:log|log` command records `{ level, message }`, when `logFailure` or `logFailureAs` runs for a failure the code handles (a Terminal failure without a user start, a clipboard write, a 30 s extension reply timeout, a rejected read the caller retries or shows as copy), then one line is recorded at level 4 (`warn`) holding the raw cause, and `logFailureAs` still returns its fallback. Test: `u8886a_a_handled_failure_logs_at_warn` in `apps/desktop/src/app/`.

**U8886b only a bug logs at error.** Given the same fake App, when the code reaches a state it treats as a bug (a broken invariant, a refused contract), then the line is recorded at level 5 (`error`) through a separate named function, and no handled-failure path reaches it. Policy: the level is chosen by the function a caller names, never by a parameter a caller can omit. Test: `u8886b_a_bug_logs_at_error_through_its_own_function` in `apps/desktop/src/app/`.

**U8886c a handled rejection writes at most one warn line and no bare `console.error`.** Given a rejection roundup already retries or shows as copy (the calls in `todo/state.ts`, `webLinks.ts`), when it rejects, then one `warn` line holding the cause is written through `logFailure` and nothing prints through `console.error`; what the user sees is unchanged. Policy: a lint fails on `console.error(` in `apps/desktop/src` outside the named bug path and the log's own fallback for a webview without the plugin, which prints through `console.warn`. Tests: `u8886c_a_handled_rejection_writes_one_warn_line` in `apps/desktop/src/app/`, plus the lint run by `just lint-web`.

**U8886d one cause writes one line per run of identical repeats.** Given the same failure with the same message repeated with no other line between, when `logFailure` is called ten times, then one line is recorded, and a different message or a later repeat after another line records again. Test: `u8886d_a_run_of_identical_failures_writes_one_line` in `apps/desktop/src/app/`.

Checks on `origin/main` (regression anchors, not evidence that these clauses pass):

1. `scenarios/ui-unrequested-failures.md`, heading **U8004a a failure of work the user did not start shows nothing**: the failure still reaches the log with its raw cause and shows nothing.
2. `apps/desktop/src/terminal/u8004_unrequested_failures.test.tsx`, `u8004a_a_program_clipboard_write_failure_only_logs`: the clipboard failure still logs once and shows nothing.
