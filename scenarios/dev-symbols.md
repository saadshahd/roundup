# Dev builds keep their symbol files

Module: `apps/desktop/src-tauri/src` (`updater.rs` and a new symbols module beside it), `.github/workflows/check.yml` (`publish`), `tools/release/` (`symbolize.py`, `promote.test.py`). Ids: DS11670a–DS11670c. Work order: [#11670](https://github.com/saadshahd/roundup/issues/11670) (refs HD8493e, DF7078b). Terms: Channel, Daemon, Update exit (`GLOSSARY.md`).

CI keeps a build's symbol file for one day (`retention-days: 1` of the `unsigned-bundles-dev` artifact), so a hot sample (HD8493d) taken a day after an update cannot be read ("no symbol file for build UUID", exit 1 of HD8493e). `just promote` already keeps the symbol file of a promoted build in `~/.roundup/symbols` (`ROUNDUP_SYMBOLS` overrides it); a Dev build installed by the updater has none there. No Daemon, Message or wire change; no new contract name.

**DS11670a the Dev feed carries each build's symbol file.** Given a green push to `main`, when `publish` uploads the Dev bundle (DF7078b), then it uploads the build's `rupd-<build UUID>.dSYM.tar.gz` (the file `symbolize.py pack` writes) to the `dev` release before `latest.json`, and the deletion of older Dev assets removes the older symbol file with them, so the release still holds one Dev build. Test: `ds11670a_publish_uploads_the_symbol_file_before_the_feed` in `tools/release/check.test.py`, over the planted workflow, asserting the upload step precedes the feed upload and the cleanup names the symbol file pattern.

**DS11670b an installed Dev build keeps its symbol file.** Given the Dev channel and a successful install (U7208b or U10408d), when the updater has installed the bundle and before it leaves the Daemons and relaunches, then it downloads that build's symbol file from the release asset the feed's `url` sits beside and writes it as `<build UUID>.dSYM.tar.gz` in the symbols folder (the `symbols_dir()` of `promote.py` and `symbolize.py`; created when missing), after which `symbolize.py` on a sample of that build prints function names instead of exiting 1. Stable and Source builds download nothing. A symbol file that cannot be fetched or written never fails or delays the install: it is logged in one line through `diagnostics::report` and the install, Update exit and relaunch proceed. Tests, in `apps/desktop/src-tauri/src` with a fake download and a temp folder: `ds11670b_a_dev_install_writes_the_symbol_file_by_uuid`, `ds11670b_a_failed_symbol_download_still_installs`, `ds11670b_stable_installs_download_no_symbol_file`; and `ds11670b_symbolize_reads_the_kept_file` in `tools/release/promote.test.py`, running the helper on a sample whose symbol file the updater test wrote, with `atos` replaced by a fake.

**DS11670c only the last 10 builds stay.** Given the symbols folder holding `<UUID>.dSYM.tar.gz` files, when the updater has written a new one, then it deletes the oldest by modification time until at most 10 `<UUID>.dSYM.tar.gz` files remain, never the one just written, and touches no other file in the folder. Test: `ds11670c_the_eleventh_symbol_file_removes_the_oldest` in `apps/desktop/src-tauri/src`, over a temp folder with eleven files of distinct times and one unrelated file. Policy: the cap bounds disk use at 10 files; `just promote`'s `keep_symbols` is unchanged and its kept files count toward the 10.

## Reuse (rule 9, for the implementing PR)

The updater's existing `tauri-plugin-updater` and HTTP client download the file; the PR names the installed HTTP dependency it uses and adds no second client.

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p desktop -E 'test(ds11670)'` | exit 0, all four ids selected | command, exit code, failed test or missing selection |
| `python3 tools/release/check.test.py` | exit 0 | command, exit code, failed test |
| `python3 tools/release/promote.test.py` | exit 0 | command, exit code, failed test |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
