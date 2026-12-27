# UI: a Changes row reads as a name, its numbers and one mark (U8009a–U8009d, U8034)

**U7696b, U7700c and U7703 retired by U8702.** A row carries no moves count, no finding signal and no stop.

Module: `apps/desktop/src/changes/` (`ChangedTree.tsx`, `ChangesView.tsx` list, `copy.ts`, `styles.css`), the fake App and the U26 harness. Ids: U8009a, U8009b, U8009c, U8009d, U8034. Work order: [#8009](https://github.com/saadshahd/roundup/issues/8009); the chain after it is #8010 (open on code), #8011 (steps) and #8012 (change map), each its own scenario. Owner, 2026-11-26/27, on the Changes list: "We need to work on this view design and active state etc. I find that view very hard an annoying to navigate and a pure wall of text"; of what hurts most: "Too many steps to reach code", "rows look alike", "the tabs are unclear"; on draft 1 "worried of noise and uncessery information overload"; on draft 2 "fits". Scope: the list and the header above it. No Daemon method, Message or contract change: counts and signals come from what the list already holds.

**Precedence.** A design check (the critic, a D-check) that reads a decision here as a defect changes how it is drawn, never the decision. When both cannot hold, `ask` (`flag:needs-user`).

**Amended by CHV1–CHV9** (`scenarios/ui-changes-view.md`, #12826): no length bar and no tabs; the Issue's "A row" table and pictures replace the sketch this file drew.

**Words.** Each word is asserted through `copy.ts` (rule 10). Layout and looks (U8009a to U8009c's weight, colour and ground) have no Vitest test: the design critic judges them from U8009d's captures against the Issue's pictures.

**U8009a a row holds a name, its numbers and one mark.** Given the fake App, then:
- **Row.** A row draws its name and its numbers as the Issue's "A row" table says: `+a −r` on a folded group, a file and a module of one file, none on an unfolded group, a side that is 0 left out, the minus `−`, thousands with a comma. It draws no bar and no digit beyond the numbers. One mark at most (U8034) stands before the numbers. Asserted in `u7678a_files_show_only_inside_their_module_and_its_counts_only_when_folded` and `u7610b_rows_show_the_daemon_counts_and_a_binary_file_shows_none`.
- **Name.** A row's accessible name says its name, its file count, its `+added -removed` and each signal in words, as `2 repeats · 1 finding`, so nothing the row does not draw is lost to a reader of the name. Asserted in `u8034_a_rows_mark_is_one_control_whose_tooltip_and_name_say_its_most_urgent_signal`.

**U8009b two rows that share a name show their folder.** Names are as CHV1 says: the shortest one no other row in its scope has, the folder grey, a file in a group naming its folder only when two files of the group share the name. Asserted in `chv1_a_module_of_one_file_is_one_row_and_a_name_two_rows_share_shows_its_folder`.

**U8009c the open row stands out.** Given the open view, then:
- **Open row.** The open row has a left accent bar and a solid ground; a faint wash is not enough. Policy; the critic judges it from U8009d's captures.
- **No tabs.** The list has no tabs, no counts on tabs and no line under them: it is one list (CHV1).
- **No change to the open item.** Opening Changes landing on code and a key or click reaching any item's code are #8010's and #8011's; this order changes no landing.

**U8009d the rendered rows at 1512 by 950 and at 388 px.** Given the U26 harness on the 14-module fixture of U7679f, dark and light, then these draw: the rows folded and unfolded with their numbers, a mark of each kind, a shared name with its folder and the open row, at the centre's 388 px minimum. D2, D5, D6 and every Check passing on `main` still pass. Run `just capture U8009d`; evidence under `artifacts/ux/U8009d/`, uncommitted. The critic compares the captures to the Issue's pictures. Asserted in `u8009d_the_rows_are_captured_for_the_critic`.

**U8034 a row's one mark is a repeat or a note.** Given the lens fixture (U7679), the flow fixture (U7683) and the fake App, then (the owner, 2026-11-27, on the dot: "I have no idea what it's trying to tell me"; the sketch below picked):

```
  stillMotion     +14 −3      ⧉      ⧉ repeats code (amber)
  guessed         +5          ✎      ✎ has notes (grey)
hover ⧉: "2 repeats"
```

- **Icon.** The row's mark is the icon of a repeat (`copy`, amber) or else a note (`message-square`, grey) (`@lucide/solid`); tool findings, risk marks and moved code draw no icon and are words in the row's accessible name. A row holds one mark at most, and no legend line is drawn. Policy; the critic judges the icon and colour from U8034's captures.
- **Words.** The mark is one control. Its tooltip and accessible name are its words with the count, as `2 repeats` (`copy.repeatsCount`) or `1 note`; a module holding two repeats and a note says `2 repeats`. The row's own accessible name keeps every signal's words, a finding's `1 finding` (`copy.findingsCount`) among them (U8009a, "Name"). Asserted in `u8034_a_rows_mark_is_one_control_whose_tooltip_and_name_say_its_most_urgent_signal`.
- **Click.** A click on the icon opens the item at its first flagged line, as #8011 decides for the dot; #8011's "dot" means this icon. Policy; #8011 asserts it.
- **Captures.** The U26 harness draws the list at 1512 by 950 and at 388 px, dark and light, with each icon. D2, D5, D6 and every Check passing on `main` still pass. Run `just capture U8034`; evidence under `artifacts/ux/U8034/`, uncommitted. The critic compares the captures to the sketch above.

Not wanted (U8034): more than one mark on a row, a legend line, a Vitest test of looks (rule 10). Blocked by #8027, which changes the same rows; the code is a separate Implement Issue.

**Amended.** U8009a ("Row": "one dot" becomes one icon, by U8034), U7678a ("Modules": a module row shows its name and its bar and dot, not its file count and `+added -removed`; its test `u7678a_the_list_groups_files_by_module_with_summed_counts` asserts the counts through the row's accessible name and the open row), U7679a ("Switch": the lens label leaves and each segment carries its count; `u7679a_the_switch_names_the_four_lenses_in_order_and_choosing_one_changes_the_list` reads the name before the count), U7680a (the row's check glyph stays, and still shows in the accessible name), U7854a (rows read whole: a row's text is a name, a bar and a dot). Kept: U7679b to U7679f, U7680b to U7680f, U7683a to U7683h, notes. The dot reads the signals main holds; a mark a later Issue adds joins it.

Not wanted: a number or a word on a row beyond the open row's counts, a new Daemon method or contract change, a Vitest test of looks (rule 10), the change map (#8012), a landing on code (#8010), the steps to code (#8011) and the file bar above each diff (its own Issue).

Checks on main (numbered references, not claims that this specification implements them):

1. `scenarios/ui-changes-modules.md`, U7678a and U7678b: the rows and a module's name.
2. `scenarios/ui-changes-lenses.md`, U7679a and U7679c: the switch and the Overview.
3. `scenarios/ui-changes-viewed.md`, U7680a, U7680b and U7680d: the mark, the next item and the changed state.
4. `scenarios/ui-changes-layout.md`, U7854a: the rows read whole.
5. `scenarios/ui-changes-repeats.md`, `scenarios/ui-changes-moves.md` and `scenarios/ui-changes-notes.md`: the signals the dot stands for.
6. `apps/desktop/src/changes/ChangedTree.tsx`, `label`: the row's accessible name.
7. `apps/desktop/src/changes/copy.ts`, `lenses` and `repeatsCount`: the words.
