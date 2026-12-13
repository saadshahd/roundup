# The panel catalogue grows by nine kinds for hum's waits, and rupd validates a `show` against it (EPC8068a–EPC8068e)

Module: `crates/rupd` (`src/extensions/`, `hello`), `crates/contracts` (`src/extension.rs`), `packages/contracts/generated/`, `packages/contracts/extension/history/`, `crates/rupd/tests/`. Ids: EPC8068a–EPC8068e. Work order: [#8068](https://github.com/saadshahd/roundup/issues/8068). Part of the Extension panels chain (spec [#8049](https://github.com/saadshahd/roundup/issues/8049), `scenarios/extension-panels.md`); it builds on EP3, EP8, EP9 and EP11. No App drawing: the App draws the kinds in #8069 and #8070.

Decided by the owner (2026-11-28):

- The look is hum's panel: one question per wait, two to four fact rows, one default action, runs, pull request and Pad behind one fold.
- The catalogue only grows: `stack`, `heading`, `text`, `row`, `chip`, `button` and `input` keep every name and field (EP3); no field takes a note (notes go through the Ask bar, EP20); a panel shows no cost or cap numbers, and no token numbers except the Session chart's own labels (EP10, P14).
- A wait's list row is a kind icon and a title: no time, count or badge.

**Precedence.** A design check that reads a decision here as a defect changes how it is drawn, never the decision. When both cannot hold, `ask` (`flag:needs-user`).

## Checks on main

1. `crates/contracts/src/extension.rs`, constants `COMPONENTS` and `MAX_LABEL`, and enum `Element`: the seven first kinds and the label cap.
2. `crates/rupd/src/extensions/panels.rs`, the panel validator (`MAX_ELEMENTS`, the label cap check): refuses an unknown kind or field with `shown {refused}`.
3. `crates/contracts/tests/ext_accretion.rs`: refuses removing or renaming a field, value or frame.
4. `crates/rupd/tests/ext_fixtures.rs`, function `ep11_echo`: runs every folder of `crates/rupd/tests/extensions/`.

## The nine kinds

**EPC8068a each new kind with valid fields is shown.** Contract change (the Contract recipe). Given a `show` whose panel holds one element of each new kind, then rupd answers `shown {render}` and `panel.changed`, and the panel read returns it. The kinds and their fields, all new: `wait-row` (icon, title, `children`, optional `selected`), `step-track` (steps, `at`, `passed`, tone, label), `decision-head` (question, optional reason), `fact-row` (icon, label, glyph, value, mono or plain, note, tone), `value-chip` (text, tone `text`, `amber` or `red`), `choice-row` (title, `pick` or the settling run `find` or `spike`, the option it beat), `error-excerpt` (first line, hidden line count, full text), `action-bar` (one default `button` and quiet `button`s as children) and `history-fold` (summary line, run outcomes, the last three runs, count of earlier runs). `button` gains an optional `icon`; no other old kind changes. Text is plain and every label, value and excerpt is capped (the implementing run names the caps in `contracts`, beside `MAX_LABEL`). Each kind and field is named in `GLOSSARY.md`. Tests: `epc8068a_each_new_kind_with_valid_fields_is_shown`.

**EPC8068b an unknown kind, icon or field, and a missing required field, is refused with a cause.** Given a `show` naming a kind, an icon, a glyph, a tone or a field outside the catalogue, or omitting a required field of a new kind, then rupd answers `shown {refused: {code, cause}}`, the cause names the element and what failed, and no render is minted. The icons are a closed, add-only list in the contract: `scan-eye`, `list-checks`, `file-diff`, `message-square-text`, `scale`, `square-terminal`, `file`, `triangle-alert`, `gauge`, `history`, `message-circle-question`; choices `split`, `search`, `flask-conical`; glyph icons `circle-check`, `circle-x`, `contrast`; quiet actions `rotate-ccw`, `message-square-diff`, `square-pen`, `square-stop`; wait kinds `git-pull-request`, `circle-x`, `wrench`. Tests: `epc8068b_an_unknown_kind_icon_or_field_is_refused_with_a_cause`, `epc8068b_a_missing_required_field_is_refused_with_a_cause`.

**EPC8068c the first set validates as before.** Given the first set's kinds with the fields they had before this change, then every panel that was `shown` stays `shown`, and `ext_accretion` (`ep3_the_generated_schema_equals_the_newest_snapshot`, `ep3_a_snapshot_that_adds_an_optional_field_passes`, `ep3_a_snapshot_that_drops_a_field_fails_naming_the_field_and_direction`) passes with a new snapshot in `packages/contracts/extension/history/` and no old snapshot edited. Test: `epc8068c_the_first_set_still_validates_and_the_snapshot_only_grows`.

**EPC8068d `hello.components` lists the first set and the nine.** Given an Extension granted `panel`, then `hello.components` holds `stack`, `heading`, `text`, `row`, `chip`, `button`, `input` and the nine new kinds, and the first seven keep their order. Test: `epc8068d_hello_components_lists_the_first_set_and_the_nine`.

**EPC8068e a catalogue fixture runs and takes a click.** Given a new folder `crates/rupd/tests/extensions/2026-12-catalogue-<hash6>/` (named by EP11's hash rule, no fixture edited or deleted) whose Extension shows a panel using all nine kinds, then `ext_fixtures` runs it as a case named by its manifest `name` and, when the attested connection clicks its default `button`, the Extension receives a `click` frame carrying the stored `action` and `args` (EP9). Tests: `epc8068e_catalogue` (`crates/rupd/tests/ext_fixtures.rs`), with EP11's hash test covering the folder name.

Policy, out of scope: any App drawing; a webview, HTML, markup, link or image from an Extension. Observer: `loop/rules.sh vocab` exits 0.
