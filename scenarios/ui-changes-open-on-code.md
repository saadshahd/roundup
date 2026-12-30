# UI: Changes opens on the first row's code, and J and K walk the files (U8010a–U8010d)

U8010a amended and U8010d retired by CVF1a (`scenarios/ui-changes-viewed.md`): the view opens on the item `createChangePlaces` remembers, else the first item of the list, and the header holds no Send notes button.

U8010b retired by CHV1–CHV9 (`scenarios/ui-changes-view.md`, #12826): the view has no Overview. U8010a and U8010c are read as CHV1–CHV9 say.

Module: `apps/desktop/src/changes/` (`ChangesView.tsx`, `ChangedTree.tsx`, `copy.ts`, the key handling), the fake App. Ids: U8010a, U8010b, U8010c, U8010d. Work order: [#8010](https://github.com/saadshahd/roundup/issues/8010), after #8009 (rows and tabs); the chain continues with #8011 (steps) and #8012 (change map). Owner, 2026-11-26/27, on the Changes list: "Too many steps to reach code"; on draft 2: "fits but now we need to optimise interactivty and ux and user steps to goal". Scope: the list and the header above it. No Daemon method, Message or contract change: the landing reads the listing and the marks the view already holds, and notes go by the same batch and the same Message as today (U2540c).

**Precedence.** A design check that reads a decision here as a defect changes how it is drawn, never the decision. When both cannot hold, `ask` (`flag:needs-user`).

**U8010a opening Changes shows the first row's code.** Given a list of owned changes, the fake App and an Agent with no remembered place, then:
- **Landing.** The view opens the first row's code (CHV1's order), at its top, with focus in the list, and calls `agent.compareFile` for that item's files before any click or key; the other modules' files are not read. Asserted in `cvf1a_the_view_opens_on_the_first_item_and_reads_no_other`, replacing `u8010a_the_view_opens_on_the_first_unviewed_items_code_with_no_click`.
- **Remembered.** Reopening for an Agent with a remembered place restores it (U7679c's "Reopening"), and a changed Compare value or group (U7674e) opens the first row again. Asserted by the tests those ids already name; no test is added.

**U8010b the Overview is a header icon, and the list holds items only. (retired)** Retired by CHV1–CHV9 (`scenarios/ui-changes-view.md`, #12826): the Overview, its icon and key `h` go; the list holds the item rows only.

**U8010c J and K walk the files.** Given the open view with no note field, text input or editor holding focus, then:
- **Wrap.** `j` and `k` are CHV4's: the next or previous file opens, round the ends, and a folded `Deleted`, `Generated` or `Lockfiles` group is one stop. While a find holds letters they step the shown files, wrapping, and with the open file not among them J opens the first and K the last. Asserted in `chv4_j_and_k_step_files_take_a_folded_group_as_one_stop_and_wrap`, replacing `u8010c_j_from_the_last_item_wraps_to_the_first_and_never_to_the_overview`.
- **The ? list.** Its J and K line reads "J and K go to the next and the previous file." and its Up and Down line "Up and Down move between the items." in `copy.ts`. Asserted in `u7675e_question_mark_lists_the_keys`.

**U8010d a fully viewed tab offers Send notes.** Given the open view, the fake App and a lens whose items are all viewed (U7680a), then:
- **With notes.** The header's progress ("All N viewed") gives way to a Send notes icon button, with its tooltip and accessible name `copy.sendNotesTo(<Agent>)` as U2540c's batch button reads, and pressing it sends the note batch as one Message exactly as the batch's button does: one `message.send` call, the same text and the same failure and retry states. With one note and every item viewed, the header holds the button and no progress text. Asserted in `u8010d_with_every_item_viewed_and_one_note_the_header_sends_one_message`.
- **No notes.** With no note the header reads "All N viewed" and holds no button. Asserted in `u8010d_with_every_item_viewed_and_no_note_the_header_reads_all_viewed`.
- **Not yet.** With an unviewed item left, the header reads "N of M viewed" whatever the notes (U7680a's "Progress"), unchanged. Asserted by `u7680a_the_header_reads_n_of_m_viewed_then_all_m_viewed`.
- **Kept.** The batch's own button, its notes and U2540c's delivery are as built; this button is a second way to the same batch, and pressing either leaves one batch, never two. Marking Viewed opening the next unviewed item (U7680b) is as built. Asserted by the tests those ids name.

**Amended.** U7679a, U7679c and U7679e are retired in part by CHV1–CHV9 (see their file). U7680a ("No item") and U7680b ("Nothing left") are read by their files' current text. U8009c's "No change to the open item" is this order's U8010a. Kept: U7679d, U7680c to U7680f, U8009, notes and the batch.

Not wanted: a text button (icons with tooltips, owner 11-26), a change to how notes are sent, a Daemon method or contract change, a Vitest test of looks (rule 10), the steps to code (#8011) and the change map (#8012).

Checks on main (numbered references, not claims that this specification implements them):

1. `scenarios/ui-changes-lenses.md`, U7679a, U7679c and U7679e: the lens, the Overview and the keys.
2. `scenarios/ui-changes-viewed.md`, U7680a to U7680c: the marks, the next item, the progress.
3. `scenarios/ui-changes-rows.md`, U8009c: the tabs this follows.
4. `scenarios/ui-diff-notes.md`, U2540c: the batch and its one Message.
5. `apps/desktop/src/changes/NoteBatch.tsx`, `NoteBatch`: the batch's Send button.
6. `apps/desktop/src/changes/copy.ts`, `viewedProgress` and `sendNotesTo`: the words.
