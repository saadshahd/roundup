# UI: a dismissed unconfirmed removal says what it means

Module: `apps/desktop` (the webview). Ids: U12365a.

Acceptance for [#12365](https://github.com/saadshahd/roundup/issues/12365). Owner report: after Dismiss on an unconfirmed Remove, the failure line read "Remove GPUI Cursor is still unconfirmed." and the owner could not tell why it was an error, what it meant, what to do or what was lost. Policy: no new RPC, App seam command, Token or domain term; the line is the failure line of U5170b and the copy lives in `apps/desktop/src/state/copy.ts` (`deleteStaysUnconfirmed`).

**U12365a the line after Dismiss says what happened, what to do and what is lost.** Given a Rail removal whose `rail.remove` acknowledgement was lost (U5170b), when the user presses Dismiss, then the failure line:

- names the item and says the Daemon never answered, so it may or may not be removed;
- says what to do: look for it in the Rail, and if it is still there, Remove it again;
- says what is lost: nothing is deleted by the App, and Undo for this removal is not offered;
- carries the same wording for a Todo, Pad or redo left unconfirmed, naming that kind in place of "Remove", and for the many-name form of U11750a;
- still ends the block, so a later Remove sends `rail.remove` (U5170b).

Test: planned `u12365a_dismissed_unconfirmed_removal_says_what_to_do_and_what_is_lost` in `apps/desktop/src/rail/menu/u5170_remove_blocked.test.tsx`, asserting the line contains the name, "may or may not", the Rail instruction and "Undo", for a Rail removal, a Todo delete and a many-name removal, and that the next `rail.remove` is sent. The exact wording beyond those tokens belongs to the design critic (policy).
