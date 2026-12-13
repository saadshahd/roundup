# UI: the Combobox passes its highlight straight to the Command (U9864a)

Module: `apps/desktop` (the webview). Ids: U9864a. Work Issue: #9864. Webview only: no App seam command, no Daemon method, no `packages/contracts/` file.

**U9864a a Combobox mounted and unmounted in one turn with a highlighted row does not overflow the stack.** Given a Combobox (`apps/desktop/src/ui/Combobox.tsx`) whose highlighted row names a choice, when it mounts and unmounts in the same turn, then no stack overflow is thrown and the Command receives `highlighted()` as its `value` directly, with no `settled` signal in `Combobox.tsx`. Policy: `@ui-sdk/core` and `@ui-sdk/solid` are upgraded together (`apps/desktop/package.json`) to a release newer than 0.1.0-beta.5 whose Command does not recurse on that unmount; the build run names the release and its evidence. Test: `u9864a_mount_and_unmount_in_one_turn_with_a_highlighted_row_does_not_overflow`, in `apps/desktop/src/ui/combobox_picker.test.tsx`; the Combobox tests there and the Switcher's `u529_` and `u5240_` tests keep passing unchanged.

Reuse (rule 9): the installed ui-sdk Command is kept; the fix is its upgrade, with no new machinery. Implementation is #9864.
