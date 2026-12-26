# UI: Settings row actions are icon buttons

Module: `apps/desktop/src/settings/` (`MachinesSettings.tsx`, `PhoneSettings.tsx`, `AllExtensions.tsx`, `ExtensionPage.tsx`, `AlertSettings.tsx`, `ShortcutSetting.tsx`, `SettingsShell.tsx`, `UpdateRow.tsx`) and `apps/desktop/src/ui/`. Ids: U11216a–U11216c.

Acceptance for #11216, decided by the owner (2026-12-20): Settings uses word buttons where the App uses icon buttons; the owner took "Text buttons (Remove, Update, Sign out, Save, Reset, Back) where icons fit" from the Pad "Settings Audit: Findings And Draft" (standing taste: icons, not text actions). Amends MC70 and MC71 (`scenarios/machine-settings.md`), MC75 and the phone and extension Settings rows: each keeps its accessible name, so a test that finds it by role and name still passes. No new Token or motion.

## Checks on main

1. `scenarios/machine-settings.md`, headings `MC70 App Settings has a Machines page`, `MC71 Remove forgets the Machine in herdr-core, and every Machine action fails in one plain sentence` and `MC75 Update shows only for an older herdr-core, and runs against an older one`: the word buttons U11216a replaces by icons.
2. `docs/design-system.md`, heading `The checks`, and `apps/desktop/src/testing/checks.ts`, functions `d2`, `d5` and `d6`: type/space, contrast and control targets. Every Check passing on main remains passing; the icon buttons use existing Tokens and the App's icon button in `apps/desktop/src/ui/`.

**U11216a a Settings row action is an icon button with a tooltip and its word as accessible name.** Given any Settings page, then these controls show a Lucide icon and no visible word, each with a Tooltip reading its word and an accessible name equal to that word: the side list's **Back** (arrow-left) and **Forward** (arrow-right); Machines **Add a machine** (plus, in the group head), **Update** (download) and **Remove** (trash); Phone **Add a phone** (plus) and **Sign out** (log-out); Extensions **Add extension** (plus, in the group head; the source field still opens behind it), **Remove** (trash), **Reset** on a bundled extension (rotate-ccw) and **Update** (download); Shortcuts **Reset** (rotate-ccw). Each activates exactly what its word button did (MC70, MC71, MC75). Tests: `u11216a_row_actions_are_icon_buttons_named_by_their_word` (`apps/desktop/src/settings/`, by role and name per page: the button is found, holds an svg and no text node, and its Tooltip shows the word on focus).

**U11216b dialog buttons and form submits stay words.** Given the Add machine dialog and any Settings form, then **Done**, **Close**, **Cancel**, the dialog's **Add machine** and **Save** are word buttons. Tests: `u11216b_dialog_buttons_and_save_stay_words` (`apps/desktop/src/settings/`, by role: each holds its visible word).

**U11216c a busy icon button keeps its size.** Given an icon button whose action is busy (Update, Sign out, Remove, Reset), then its box is the same before, during and after the busy state, and it stays disabled until the action settles. Tests: `u11216c_a_busy_icon_button_keeps_its_box_and_is_disabled` (`apps/desktop/src/settings/`, with a pending action: the button's rendered content is one icon-sized element in both states, `aria-busy` or `disabled` is set while pending).

Policy: apply rule 9 first: use the App's existing icon button (`apps/desktop/src/ui/`) and Tooltip, not a new component. Observer: the design critic on `just capture U11216a` at 1512×950, dark, `tree-40`, against the approved drafts in the Issue; an icon read as a defect changes the check, not the buttons (owner-approved).
