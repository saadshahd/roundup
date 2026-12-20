# UI: Settings empty states tell the truth

Module: `apps/desktop/src/settings/` (`EarlierVersions.tsx`, `PhoneSettings.tsx`, `copy.ts`) and `apps/desktop/src-tauri/src/earlier.rs`. Ids: U11213a–U11213c.

Acceptance for #11213, from the owner (2026-12-20): Settings shows empty-state lines that can be false. Builds on U10408a–b (`scenarios/ui-updates.md`) and the phone list (`scenarios/phone.md`). No new Token, preference or motion.

**U11213a the Dev channel says why it lists no earlier versions.** Given a Dev build (`0.1.0-dev.<n>`, CH7077f), whose release holds no `versions.json`, when Settings › Updates shows the group `Earlier versions` and its read has succeeded with no rows, then the group shows `The Dev channel keeps only the newest build.` and not `No earlier versions.`. A Stable build with no older version still reads `No earlier versions.` (U10408b), and Stable still lists and installs earlier versions (U10408a, U10408d). The line is the owner's wording (policy); a review or design check changes around it, never the line. Tests: `u11213a_the_dev_channel_says_it_keeps_only_the_newest_build`, `u11213a_stable_with_no_older_version_still_says_none` (`apps/desktop/src/settings/`, the fake App); the `u10408_earlier_versions` tests stay green.

Policy: the page learns the channel from data it already holds or from the existing `earlier_versions` reply; if that needs a seam change, follow the Contract recipe of `.agents/builder.md` in the same PR. The `Available` list's bundled hum and really offer was fixed by #11188; no work here.

**U11213b no phone line shows before the phone list has loaded or after its read failed.** Given Settings › Phone, when the phone list read is pending, then `No phone is signed in.` is absent; when the read fails, then it is absent and the failure Toast shows as before; when the read succeeded with no phones, then it shows. Tests: `u11213b_no_phone_line_waits_for_a_successful_read` (`apps/desktop/src/settings/`, the fake App with a pending read, a failing read and an empty read).

**U11213c no Settings empty state shows while its read is pending or failed.** Given each Settings page that has an empty-state line (`Earlier versions`, Phone, and any other the test finds in `apps/desktop/src/settings/copy.ts`), when its read is pending or has failed, then that line is not rendered. Test: `u11213c_no_settings_empty_state_shows_while_its_read_is_pending_or_failed` (`apps/desktop/src/settings/`), one cheap jsdom test over the pages, listing every empty-state copy and asserting absence in both states and presence after an empty success; a new empty-state line fails it until listed (policy).

## Regression checks on main

1. `scenarios/ui-updates.md`, headings U10408a–b, and the `u10408_earlier_versions` tests hold the Stable list, install and failure Toast.
2. `scenarios/phone.md` holds the phone list; a failed read still raises its Toast.
