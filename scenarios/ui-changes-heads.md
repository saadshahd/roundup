# UI: the Changes view has no bar above its list and diff (U8333a–U8333d)

Amended: U8333b amended by CVF1a (`scenarios/ui-changes-viewed.md`): the diff's first row holds the open item's path, `+a −r`, the note button and ×, with no Viewed check and no Send notes button; the list has no "Show viewed items" toggle.

**Amended by U8702: U8333b. A file has no row of its own above its diff, whether its item holds one file or several: no path, no New/Deleted word, no `+/-` counts, no note button. The first row of an item holds the item's name, counts, Viewed and Note on module; a thin unnamed line separates the files of one scroll.

Module: `apps/desktop/src/changes/` (`ChangesView.tsx`, `ChangedTree.tsx`, `DiffReader.tsx`, `styles.css`, `copy.ts`), the fake App and the U26 harness. Ids: U8333a, U8333b, U8333c, U8333d. Work order: [#8333](https://github.com/saadshahd/roundup/issues/8333); it replaces the two-heads design of #8026, whose U8026a–U8026d merged in #8043 and were never built, and they are retired here. The owner's patch and its two screenshots (draft 2, one file and four files) on the Issue are the approved look.

Owner, 2026-11-29: "I want the text above the changes side and main all of it to be removed so only needed action is to close changes." "the margin the side and diff main has is unnecessary they should cover fullscreen." He picked *Always Changes* (the Tree / Branch / Changes picker goes), *Keys and rows* (⌂ becomes the key `h`; "N of M viewed" goes) and *One row each side* (below).

No Daemon method, Message or contract change. App code the picker leaves with no caller is removed. Reuse: `ui/IconButton`, `@lucide/solid`.

**Precedence.** A design check that reads a decision here as a defect changes how it is drawn, never the decision. When both cannot hold, `ask` (`flag:needs-user`).

**Words.** `<Agent>` is the Agent's name, `<N>` the viewed count, `<M>` the item count. Words are read from `copy.ts`.

**U8333a nothing spans the list and the diff.** Given the open view and the fake App, then:
- **No bar.** No element spans both columns above them, and the view shows no Agent name, base ("From …"), target picker, file count, `+added −removed` totals apart from the list's head (CHV3), nor "N of M viewed". Asserted in `u8333a_the_view_shows_no_bar_name_base_picker_count_or_progress`.
- **Always Changes.** For an Agent with a Worktree the view lists `agent.ownedChanges` and offers Tree and Branch nowhere; `agent.changedFiles` is called never from the view. Asserted in `u8333a_the_view_lists_changes_and_offers_no_tree_or_branch`.
- **Close.** Clicking × or pressing Escape closes the view, unless a note field holds Escape, as U7674b's did. Asserted by `u7674b_escape_closes_the_view_unless_a_note_field_holds_it` and `u8333a_the_close_button_closes_the_view`.
- **Totals.** The list's head holds the file count and the summed `+a −r` (CHV3), which follow the listing (U7675c). Asserted by `chv3_the_list_starts_with_its_totals_and_the_find_icon` and `u7675c_the_rail_count_and_diff_totals_follow_the_list`, edited to read the head.

**U8333b one row each side.** Given the open view, then:
- **List.** The list starts with its head, the file count, the totals and the find icon (CHV3); with 2 or more repositories the group buttons sit under the head. Asserted in `chv3_the_list_starts_with_its_totals_and_the_find_icon`.
- **Diff.** Every file has a sticky title with its name, folder, status word and `+a −r` (CHV5); the note button (a module only) and × stand in the corner over the code, always in the same place. Asserted in `chv5_every_file_has_a_title_that_folds_it`.
- **Send notes.** With every item viewed and a note waiting, U8010d's Send notes icon button shows in that row beside ×. Asserted by `u8010d_with_every_item_viewed_and_one_note_the_header_sends_one_message`.

**U8333c the remote line shows only when there is something to do.** Given the fake App, then the remote line stands at the bottom of the list column in these states: remote main moved (the "Remote main has moved" words and Fetch), a fetch running (busy, "Fetching") and a fetch failed (the cause in full and Retry). In every other state (checking, current, none, fetched) no remote line shows and the list column ends at the view's bottom edge. After a successful fetch the line leaves and the list reads again as U7693c says. Asserted in `u8333c_the_remote_line_shows_for_moved_fetching_and_failed_only`.

**U8333d the rendered view for the critic.** Given the U26 harness (`u2540.html?shared` and `?dense`), then at 1512 by 950 and at 388 px, dark and light: the list touches the view's left edge and the diff its right edge with no outer margin or gutter; the list's head and the first file title share one top edge and one height; no sideways scroll; D2, D5, D6 and every Check passing on `main` still pass. Run `just capture U8333d`; evidence under `artifacts/ux/U8333d/`, uncommitted. Policy; the design critic judges layout and looks against the owner's draft 2, never a Vitest test (rule 10).

**Retired and amended.** The key `h` and the Overview, and the lens sentence, go with the tabs (CHV1–CHV9, `scenarios/ui-changes-view.md`, #12826). U8026a–U8026d are retired with their tests; nothing in the code built them. U7674b (Content and From clauses) and U7674f (one header line): no header; its test `u7674b_the_header_holds_name_from_switch_totals_and_one_close` and `u7674b_totals_follow_the_shown_group` go, held by U8333a and U8333b. U7672c (From label and switch) and U7672d (remembered pick): no switch and no pick; `u7672c_*` and `u7672d_*` tests of the switch and the remembered pick go, held by `u8333a_the_view_lists_changes_and_offers_no_tree_or_branch`. U7854c (head inset): the diff's first row and the tabs row are inset by the spacing Tokens. U7680a (Progress): no "N of M viewed" words; `u7680a_the_header_reads_n_of_m_viewed_then_all_m_viewed` goes, and U7680b's "Nothing left" no longer reads a header. U8010b (⌂ button): the key `h` replaces the button; `u8010b_the_home_icon_opens_the_overview_and_choosing_a_module_opens_it` reads the key. U7675c (header totals): the diff's row. U8041a's Head clause: no head names the base, so `u8041a_the_head_never_says_remote_without_a_remote` goes, and the remote line (U8333c) never says "remote" when the repository has no remote. U7693c: the chip is U8333c's line. Kept: U7672a, U7693c's calls and fetch rules, U8010a to U8010d's behaviour apart from the button.

Not wanted: a new top bar or head band, outer margins, a text action where an icon exists (owner, 2026-11-26), a Vitest test of looks (rule 10).

Checks on main (numbered references, not claims that this specification implements them):

1. `scenarios/ui-changes-redesign.md`, U7674b and U7674f: the header and the capture.
2. `scenarios/ui-changes-remote-main.md`, U7672c, U7672d and U8041a: the switch, its memory and the head.
3. `scenarios/ui-changes-layout.md`, U7854c: the inset.
4. `scenarios/ui-changes-viewed.md`, U7680a: the progress words.
5. `scenarios/ui-changes-open-on-code.md`, U8010b and U8010d: the Overview and Send notes.
6. `scenarios/ui-changes-states.md`, U7675c: the totals.
7. `scenarios/ui-changes-remote-moved.md`, U7693c: the remote line.
