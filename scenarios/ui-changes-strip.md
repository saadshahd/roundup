# UI: the Changes view shows code, notes and nothing else per file (U8702a–U8702c)

Module: `apps/desktop/src/changes/`, the fake App. Work order: [#8702](https://github.com/saadshahd/roundup/issues/8702). Owner: "I hate this in change view I think we should remove it", "added files should be fully green". No Daemon method, Message or contract change (#8703 removes the Daemon side).

**U8702a a file has no row above its diff but its title.** Given the open view and a group of one or of several files, then no `.diff-path` or `.diff-header` row draws above a diff; the file's title (CHV5, `scenarios/ui-changes-view.md`) is the one line that names a file, and it carries the New, Deleted or Renamed word. Asserted in `chv5_every_file_has_a_title_that_folds_it`.

**U8702b a new file draws fully green.** A New file draws the added-line ground and the `+` sign; a Deleted file stays plain. Asserted in `u8702_a_new_file_draws_fully_green_and_a_deleted_file_plain`.

**U8702c the stripped parts are gone.** The view has no Readback, Flows tab, Explain, Find defects or moved-code mark, and stored file and flow notes are dropped on load. Asserted in `u7691_group_notes.test.tsx`.
