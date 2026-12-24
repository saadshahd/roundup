# A failure that says "could not be set up" lets the user open its cause (FC12364a)

Module: `apps/desktop/src/rail/menu/` and `apps/desktop/src/app/` and `scenarios/` only for this specification. Ids: FC12364a. Work order: [#12364](https://github.com/saadshahd/roundup/issues/12364). Terms: Agent, Worktree (`GLOSSARY.md`). Extends G16 (`scenarios/worktrees.md`), AF8717g (`scenarios/agent-folders.md`) and RM9142a (`scenarios/removal-failure-cause.md`); changes no headline text and no Daemon message.

Seen on 2026-12-24: a user met "This Agent could not be set up. Retry it." with 28 Agents running and the Daemon above 30% CPU, and could not tell what was happening or why. G16 keeps the Daemon's cause of `worktree_failed` for a details line, but only the Rail menu's refusal path (`refused` in `model.ts`) passes it on; the mode restart (`modeRestart.ts`) and any path through `plainFailure` show the headline alone, so the cause is lost and the user can only retry blind.

## Checks on main

1. `apps/desktop/src/app/refusalCopy.ts`, `refusalCopy` and `failureDetails`: `worktree_failed` and `remote_unreachable` keep the Daemon's text as `details`.
2. `apps/desktop/src/rail/menu/model.ts`, `refused`: passes `failureDetails(error)` to `onFailure`.
3. `apps/desktop/src/rail/menu/modeRestart.ts`: returns `plainFailure(outcome.error)` only.

**FC12364a every line that reads "could not be set up" offers the cause in a details line.** Given a Rail action that starts or restarts an Agent (restart, mode restart, resume) and whose Daemon call fails `worktree_failed: <cause>`, when the App shows the failure, then the headline stays "This Agent could not be set up. Retry it." and a details line the user opens beside it holds `<cause>` once; the headline holds no cause text, and a failure with no cause (`worktree_missing`, `no_worktree`) shows no details line. Failing input: a mode restart answered `worktree_failed: Git deadline exceeded in plan after 15900 ms`, which today shows the headline alone. Tests: `fc12364a_a_failed_mode_restart_opens_its_cause` in `apps/desktop/src/rail/menu/` (fake App seam, asserting the headline text and the details text once) and `fc12364a_every_folder_refusal_path_passes_its_details` in `apps/desktop/src/app/` (each code of `refusalCopy` that keeps details returns them through `failureDetails`).

Not in scope: why the Daemon's Git calls were slow under that load (record findings on #12364), retry timing, any change to the Daemon's messages.

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
