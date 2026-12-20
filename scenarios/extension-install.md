# A user finds, adds, keys, updates and removes an Extension without a Terminal step (XM1–XM20)

Module: `crates/rupd` (`src/extensions/`), `crates/rup` (`ext`), `crates/contracts`, `apps/desktop/src/settings/` and `extensions/really`. Ids: XM1–XM20. Principles: P9, P14 (`PRINCIPLES.md`); EP3, EP5, EP10, EP23 (`scenarios/extension-panels.md`); HU9, HU10, HU29, HU85 (`scenarios/hum.md`); ED11–ED20 (`scenarios/extension-really.md`). Work order: [#11043](https://github.com/saadshahd/roundup/issues/11043). Tests ship with the implementing Issues.

Source: the owner (#11043). Today a user builds really with pnpm, copies `rup-extension.json` and `dist/` into `~/.roundup/extensions/really/`, exports the key in the environment roundup starts in, approves `decide` and flips toggles; a roundup started from Finder never sees a shell `export`, so every answer is an error (ED12). Aim: from a fresh app to really in shadow takes no Terminal step: turn on the really switch (the approval, HU9), paste the key, Save.

Decisions (owner, #11043): really and hum are bundled and arrive off; other Extensions arrive by Add or `rup ext add`; Extensions are found in an index file shipped with the app (no server); the key is a `secret` setting held in Keychain, write-only, with the environment variable as the fallback (amends ED12); updates are manual and show only the added capabilities, bundled ones update with the app; the Extension's row shows one line of rates. No code-hash pin and no npm provenance check on install or update: the only guard is that a new capability waits for Allow (HU85); an update that adds no capability runs new code under the old grant, an accepted risk. Install is per Mac; on and off stay per Project.

## Checks on main

1. `scenarios/hum.md`, headings `HU9`, `HU10`, `HU29` and `HU85`: the switch approves, per-Project settings, the bundled folder, and an added capability waiting for Allow.
2. `scenarios/extension-panels.md`, headings `EP3`, `EP5` and `EP23`: contracts only grow, approval, and store keys.
3. `scenarios/extension-really.md`, heading `ED12`: the variable fallback XM7 keeps.

**XM1 the All extensions tab lists what is bundled and installed.** Given a bundled Extension and an installed one, when Settings > Extensions > All extensions opens, then each row shows its name, source and version, and a bundled one that was never turned on shows off (`xm1_the_all_extensions_tab_lists_each_bundled_and_installed_extension`). Given a fresh app, then really and hum are listed and off (`xm1_a_fresh_app_lists_really_and_hum_off`). `extension.list` serves the rows.

**XM2 the Available list needs no network.** Given the index file shipped in the app bundle, when the Available list opens with the network down, then it lists the index's Extensions with name, source and version, and makes no network request (`xm2_the_available_list_reads_the_bundled_index_offline`).

**XM3 a fetch runs no code.** Given `rup ext add <npm|git|path>` or the Add button, when it runs, then the source is fetched to a staging folder outside `~/.roundup/extensions`, only the manifest is read, and no file of the Extension is executed, including install scripts (`xm3_a_fetch_stages_outside_the_extensions_folder_and_runs_nothing`). A source with no valid manifest installs nothing, removes its staging folder and is an error naming the source (`xm3_a_source_without_a_manifest_installs_nothing`).

**XM4 install, update, remove and setSecret are attested.** Given an Agent, when it calls `extension.install`, `extension.update`, `extension.remove` or `extension.setSecret`, then each is `FORBIDDEN` and nothing is fetched or changed; the methods sit behind `Gate::Attested` as the App's other user-only writes do (`xm4_an_agent_calling_install_update_remove_or_setsecret_is_forbidden`). Given the attested App, then each succeeds. `extension.list` is readable by the User and by an Agent as `extension.capabilities` is.

**XM5 Add installs and approves nothing.** Given the one native alert naming the source, the version and the capabilities the manifest asks, when the user presses Add, then the folder is installed in `~/.roundup/extensions/<name>` off, with no approval, and the alert holds no other approval step (`xm5_add_installs_the_folder_and_approves_nothing`). Given the user then turns the Extension's switch on, then that is the approval, as HU9 and U8071 have it, with no pop-up (`xm5_the_switch_approves_as_today`).

**XM6 a secret setting lives in Keychain and is never read back.** Given a manifest setting of kind `secret` (`SettingKind::Secret`), when `extension.setSecret` stores a value, then it is kept in the macOS Keychain, and no setting file, log line, Pad, Message or the Project database holds it (`xm6_a_secret_is_in_keychain_and_in_no_setting_log_or_database`). `extension.settings` and `rup ext key` report only `set` or `not set`, never the value, and no method returns it (`xm6_a_secret_reads_back_only_as_set_or_not_set`). Policy: a secret kind cannot leave the contract once added (EP3); the Keychain is reached through a Rust crate, behind a trait so tests use an in-memory store.

**XM7 the variable stays as the fallback.** Given really with no secret set and the variable its `keyVariable` setting names present, then it answers as ED12 holds (`xm7_with_no_secret_the_named_variable_still_answers`). Given a secret set, then it is used first. Given neither, then the Extension's row shows "Needs a key" and each question answers an error as ED12 holds (`xm7_with_neither_the_row_shows_needs_a_key`). Amends ED12: the key may come from the secret as well as the variable.

**XM8 an update lists only the added capabilities.** Given an installed Extension and a newer version at its source, when the user presses Update, then it is staged as XM3 does, and the alert lists only the capabilities the new manifest adds; an added capability waits for Allow (HU85), and one that adds none swaps on Update with no capability line (`xm8_an_update_alert_lists_only_the_added_capabilities`). The install record keeps source and version and no hash (`xm8_the_install_record_holds_source_and_version_and_no_hash`). A bundled Extension has no Update: it changes with the app (policy).

**XM9 the value line shows rates only.** Given an Extension that reports a value line, when its row shows it, then it holds percentages and per-call times only, and no cost, price, token or call count (P14, EP10) (`xm9_the_value_line_holds_rates_and_times_only`). Policy: the lab's numbers (97.5% held-out coverage at 0.8/0.2 with none wrong, Brier 0.003 against 0.188, 159 ms median) are the lab's, labelled so, never this Mac's.

**XM10 remove deletes roundup's state and keeps the user's.** Given an installed Extension, when the user presses Remove, then it is stopped and its folder, store keys (EP23), approval and Keychain secret are deleted, while whatever the manifest's `leaves` names stays (`xm10_remove_deletes_the_folder_store_keys_approval_and_secret`). Given really with `~/.really/roundup` holding recordings, then it is intact after Remove (`xm10_remove_keeps_what_leaves_names`). Given a bundled Extension, when the user presses Reset, then the same state is deleted, it stays listed and goes off (`xm10_reset_a_bundled_extension_leaves_it_listed_and_off`).

**XM11 two folders of one name show which one won.** Given a bundled Extension and a user folder both named `hum`, when the All extensions tab opens, then both rows show and one is marked as the one the bundled rule (HU29) chose (`xm11_two_folders_with_one_name_list_both_and_mark_the_chosen`).

**XM12 `ext` is a reserved `rup` name.** Given an Extension named `ext`, when Extensions load, then it is refused with one `extension.problem` naming the reserved name and no other Extension is affected (`xm12_an_extension_named_ext_is_refused_with_one_problem`). `rup ext add|update|remove|list|key` follows `scenarios/cli.md` for the tree, help and exit codes (`xm12_rup_ext_commands_are_in_help_and_exit_codes_hold`).

**XM13 from a fresh app, the switch and a key leave really answering in shadow.** Given a fresh app, when the user turns really on, pastes the key and saves, then really answers in shadow with `stopJudgeShadow` and `permissionAdviceShadow` on and `stopJudge` off, and no step ran a Terminal command (`xm13_switch_and_key_leave_really_answering_in_shadow`). Amends ED16: the shadow switches default on, `stopJudge` stays off, and the manifest gains `version` and `leaves`. Outside check (not a CI test, a Mac observation): a real build of the app with the bundled really answers one stop in shadow, with the key saved from the page.

**XM14 only the user writes a command.** Given a `command` setting (`SettingKind::Command`), when an Agent calls `extension.setSetting`, then it is `FORBIDDEN` behind `Gate::Attested`; when the Extension calls `$.settings.set` on it, then it is refused and the stored command is unchanged (`xm14_only_the_attested_user_writes_a_command_setting`).

**XM15 a command waits for `run`.** Given an Extension not granted `run`, when it reads `$.settings`, then its `command` settings read empty whatever they hold, and the page row says it waits for Allow (`xm15_without_run_the_extension_reads_no_command`, `xm15_a_command_row_says_it_waits_for_allow`). Granted, it reads the command the user wrote.

**XM16 header values live in Keychain.** Given a `headers` setting (`SettingKind::Headers`), when `extension.setSecret` names a header and a value, then the value is kept in the Keychain, the page and `$.settings` show each name as `set`, no file holds the value, and the Extension gets the rows in `ROUNDUP_SECRET_<NAME>` as one JSON object (`xm16_a_header_value_is_in_keychain_and_reads_back_only_as_set`, `xm16_a_header_value_reads_back_only_as_set`). An empty value deletes that header.

**XM17 the token stays in memory.** The SDK's token helper (really 0.3.0) holds the token in the add-on's memory; no setting carries it.

**XM18 a gateway address needs no key.** Given really with a gateway address and no key, then it answers; with neither, XM7 holds (`xm18_with_an_address_and_no_key_really_answers`).

**XM19 the gateway settings reach the SDK.** Given the address, headers, command, token life and token header, then really passes them to the SDK `Endpoint`: the command runs as `$SHELL -lc <command>`, the life in minutes becomes `lifetimeMs`, and `Authorization` gets `Bearer ` while another header gets the raw token (`xm19_the_settings_reach_the_token_helper`). The re-run on 401 is the SDK's own offline test.

**XM20 remove deletes header values.** Given header values kept for an Extension, when the user presses Remove or Reset, then they are deleted from the Keychain as XM10 deletes the key (`xm20_remove_deletes_the_header_values`).

Failure guards: a key in a log or the database is XM6's grep; an update under an old grant is XM8; a fetch from an Agent is XM3 and XM4; a deleted recording is XM10.
