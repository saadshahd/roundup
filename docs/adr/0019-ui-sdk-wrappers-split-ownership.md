# App controls wrap ui-sdk and split ownership of keys, focus and values

Status: Accepted

## Decision

- The caller owns a control's value; the wrapper over ui-sdk (Checkbox, Switch, Listbox, RadioGroup, Select, SegmentGroup, ToggleChoices, Combobox) never keeps one.
- ui-sdk owns keyboard navigation, highlight, dismissal and focus return (Command, Popover, Menu, Collapsible, Tabs); a wrapper handles only the keys the library leaves out (Combobox: Home, End, Tab; Select: Escape).
- A focus move a wrapper makes is a focus choice. A newer choice outranks an older one: a pick, a Menu opened by its `open` prop and an Editable's opening take focus only while no later choice exists, and the permission is read once the frame has flushed the writes.
- Where ui-sdk returns focus itself (after a Menu item runs, after an Editable ends), the wrapper keeps a permission its action took earlier, and an Editable whose caller ends the session ends it without the library's focus return.
- A prop written as a conditional is read through one memo, because it builds a memo on each read and no effect callback may do that. A closed Popover, Tooltip and Menu apply on each recompute, so their opening is a memo too.
- A Select stops Escape at the window's capture phase, so an enclosing dismiss layer never sees it, whichever registered first.
- NameField and Editable use native listeners where a stop must reach document-level key handlers, which a delegated listener cannot.
- Popover with only an `aria-label` gets a hidden title, because ui-sdk names a popover by its title, else by its trigger.
- IconButton gives the icon as the button's own child, not a spread prop.
- Combobox keys its options by group name.

## Considered

- Keeping values in the wrappers: not adopted. Two owners of one value drift apart, and acknowledged values come from the Daemon.
- Replacing ui-sdk's keys with App handlers: not adopted. It forks the library's accessibility semantics.
- Spreading the icon as a prop: not adopted. A spread re-reads every prop when one changes (the chord on focus), and an icon re-made between pointer down and up drops the click.
- Keying options by tuple: not adopted. Replacing a tuple remounts every option on each edit (Z3788d).

## Why

Library behaviour stays the library's, so an upgrade changes it in one place. The App's own rules (one focus choice at a time, one acknowledged value, the Escape that closes only the open list) live in the wrapper that needs them, and each exists to keep a click, a caret or a dismissal from being lost to an effect that ran in the same turn.

## Notes

Combobox delays its Command value until settled, to dodge an endless recursion in ui-sdk 0.1.0-beta.5; Issue 9864 removes that.

`PadRichEditor` captures the mounted text once, because a ternary prop read after setup creates a memo, which Solid 2 refuses.

A Rail row takes focus before ui-sdk's tree focuses it on a press, so that later move does not void the Terminal focus permission.
