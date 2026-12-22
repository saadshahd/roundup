# A pointer drag moves no row in the DOM; the drop waits for the Daemon

Status: Accepted

## Decision

- During a pointer drag the other rows make room by `translate`; no row moves in the DOM. The list changes only when the Daemon answers the move.
- A release shows the new order at once: the dragged row settles into its slot and waits there. The move runs once the row has landed, so a list that redraws on a move blocks no frame of the settle. If no drop animation takes the drop within a second, it commits without one.
- The rows' offsets go in the same update that redraws the list. When the list shows the order, every row leaves its waiting place; a refusal or a silent Daemon sends them back to their own places and the dragged row blends back once.
- Before the drag the list notes where the lifted row stands, text nodes included, and puts it back exactly after the library's placeholder moved it.
- Boxes between a row and the list that clip (a collapsible group) show their overflow until the drop is done; a drop reclips only the boxes its own drag unclipped. A collapsed group's rows stay inert and hidden.
- The list moves the dropped row's node when it shows the move, which drops focus, so the row takes focus back.
- In a tree, the lift motion slides rows after the Rail redrew, so the tree's cancel stops the library's own index slides.
- A tree drop's depth steps by pointer position: a level changes only once the pointer is a share of a level past the halfway mark and changes back only that far the other way; the band is never narrower than 2 px; the deepest and shallowest depths step in just inside the box edge. A depth the owner refuses at either end of a gap gives its room to the depths between.
- A pointer slide only drops the one click the browser sends after a release; drag feedback adds nothing to activation, which stays the platform's and the control's.
- A row is the drag surface; a control inside it is not, unless it is the row's handle or its own title button (`data-drag-surface`).
- After rows change above the first visible row, `scrollTop` takes the drift so that row keeps its offset, because WebKit does not anchor natively (U8890a).

## Considered

- Moving the DOM row during the drag: not adopted. The Daemon owns the order, and an unconfirmed DOM order can disagree with it.
- Committing at release with no waiting place: not adopted. A refused or late move would snap rows twice.
- Depth steps at fixed one-indent bands: not adopted. A hand at rest wanders about 2 px, and a short room squeezes levels under it.

## Why

The Daemon refuses some moves (a nest that makes a cycle, a release outside the Rail), so the shown order must be what the Daemon confirmed. The settle and the slides share one clock so rows never jump, and focus and clipping are repaired where the list's own redraw would break them.

## Notes

The rules live in `apps/desktop/src/ui/sortable.tsx`, `reorderMotion.ts` and `treeDrop.ts`.

In the Todo list, reordering retained DOM nodes can drop native focus without mounting a new button, and cancelling the library's drop animation strands the row mid-drop.

The Rail restores focus at the frame after a drop's own task. Its slide cancels running translates, subtracts any that survive, and skips sortable-shifted and collapsed rows, or distances come out wrong or doubled.
