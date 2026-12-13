# Tooltips open by keyboard focus or pointer, and Show once counts per icon name

Status: Accepted

## Decision

- A tooltip's text is either fixed for its icon (a `name`, which counts its shows) or changes with state. Every caller sets one.
- Under Show once, a fixed tooltip opens a set number of times per icon name, then never again. Choosing Show once starts every icon's count fresh.
- Counts written but not yet read back from storage are held in memory, so two quick openings both count.
- A count never joins a settings save that is failing: the store keeps one retry per key, and a count's write would replace the user's.
- Universal icons (U7413a) show no name tooltip, only their key; the accessible name stays. The list is one table; callers name a role, never copy it.
- A control's own handlers run before the Tooltip trigger's, so a press it handles can still close the tooltip. Escape belongs to the surrounding App surface; blur and pointer leave dismiss the name.
- The text mounts only while the tooltip is open, so a trigger inside a named control (a tab) leaves that control's name as it was.
- A trigger that leaves the document with no replacement takes its open tooltip with it.
- ui-sdk opens on focus only when the trigger contains the focused element, so an enclosing control passes its `onFocusIn` to open the Tooltip.

## Considered

- Counting all tooltips: not adopted. Changing text is information, not a lesson to retire.
- Writing counts through the settings save: not adopted for the failing-save case above.

## Why

A tooltip that teaches a name should stop once learned, but must never overwrite the user's own settings or lose a count to a race.

## Notes

The code lives in `apps/desktop/src/ui/Tip.tsx`, `Tooltip.tsx` and `universalIcons.ts`.
