# Removing a Rail row keeps the user in its Workstream (RSW1)

Module: `apps/desktop` (the webview). Id: RSW1. Journey: Intervene and Review. Changes no contract, RPC method, App seam command, Token or copy.

The owner, 2026-12-22: "why when I remove items for a workstream rail it atcivates the next workstream? that suck".

**RSW1 a removal never activates another Workstream.** Given a Rail row under a Workstream, when it leaves the Rail by `⇧⌘⌫`, the row menu's Remove, Remove all, or a removal the App did not ask for, and it was the selected row, then the selection moves to the next row of that same Workstream (the nearest one above the removed row), else the previous, else the Workstream itself. When the selected row stays and is in another Workstream than the removed row, the selection does not move, also when the removal fails. A row with no Workstream above it keeps U358, U5690d and H7200d as they were; H7200d's taker still comes first. Narrows U358 and U5690d ("the next row, else the previous") to the rows of that Workstream, and H7200d's "else nothing is selected" for a removal under a Workstream. Tests (`rsw1_`), in `apps/desktop/src/rail/rsw_remove_stays.test.tsx`.
