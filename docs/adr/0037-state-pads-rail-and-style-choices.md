# Why App state, Pads, the Rail and style sheets are built as they are

Status: Accepted

## Decision

Each line is a choice in `apps/desktop/src` that the code cannot explain by itself.

### Lists and reads

- The Pad and Todo lists reconcile rows in place, so a separate signal tells an observer of the whole list that a reply landed, and an equal reply still answers.
- A burst of changes waits one microtask and shares one read, because an event handler's write lands before the read it asks for.
- A list read already asked answers before a later row read, so it never overwrites the newer row.
- A list reload waits for every patch, so a patch that falls back to a reload leaves the patching set first or it would wait on itself.
- A state subscribes before its first fetch, so no Event between the two is lost.
- The first read passes `loadingValue`, so it answers nothing instead of suspending its reader.
- Rail fetches run one after another and Events wait behind them, because the answer may predate them.
- Only the listed read methods replay after a reconnect; subscriptions, cursor acknowledgments and commands never do.
- Connection teardown is registered while its owner is current, so a tab closed during setup does not keep its recovery resource.
- A tab replaced with the same exit does not abort the registration a newer connect made.
- A Project tab's `generation` counts reopens, so a new Daemon's connection replaces the old one whole.
- Only a change of Project asks for focus, never from inside a dialog.
- Several tab closes answer together, so each takes the list as the one before left it, before `tabs()` shows it.
- A rename that may have applied, or an `INTERNAL` answer, is settled by the Daemon's own list, because only a domain refusal proves rejection.
- `INTERNAL` and `UNKNOWN_OUTCOME` can follow a committed Ask intake, so neither proves refusal.
- The fine clock has its own signal, so a 1 s read does not speed up the Worktree cadence that follows `now`.

### Drafts, saves and undo

- The draft holder is one per Project: reading or copying never submits or resumes autosave, and credential drafts stay in memory.
- The draft holder never holds vendor Terminal output; `submit` marks a snapshot, `settle` needs that revision's outcome, and `retry` retries storage only.
- A storage job waits one tick before it commits, because callers rely on the commit settling later and an idle queue starts at once.
- A draft reply resumes its caller through one promise, so no extra wrapper delays it.
- An import draft keeps the saved schema's key order, so its own write does not read back as an outside edit.
- A settled import is snapshotted before its revision is discarded, so reconciliation cannot restore it.
- The undo count drops in the tick the call settles, so a key on its failure line is not refused.
- A failed undo's row returns first, because a failure line about a row the Rail does not show clears itself.
- A Todo body's save pause has no owner, because an editor binds inside an effect, which allows no cleanup.
- A late selection event from a closed editor must not restore a discarded revision.
- A press outside a field saves after the focus move, and a refused save reopens the field only if nothing outranks it.
- A Pad's baseline always moves to the last loaded or saved text; the field follows only while the user is not typing.
- A Pad's own save reply owns its acknowledgement, so an echo does not erase an undo back to the old text.
- A closing Pad takes its snapshot before the lazy editor is destroyed, and queued writes keep its name and connection.
- `pad.read` cannot acknowledge a write, because identical bytes may be another writer's, so unknown snapshots stay.
- Discarding a Pad draft comes before settling the editor, which would otherwise keep a new one.

### Editor, drawings and tables

- A stored drawing loads with `restoreElements`, because converting it again detaches every arrow.
- Loading a drawing may change element versions, so only the user's gesture counts as an edit.
- A drawing is fitted after the canvas is measured, at 60% of its 360 px height, which clears Excalidraw's footer and toolbar.
- Every scene is captured at once, so a reload during a gesture does not lose it.
- A drawing's React root is unmounted in a microtask, because unmounting during React's render throws.
- Excalidraw's dark canvas draws through `invert(93%) hue-rotate(180deg)`, which the colour mapping reverses.
- Mermaid wraps each `click` line's box in its own link, so those lines are removed before drawing.
- Excalidraw's view mode reports no hit, so a click's scene point is tested against the boxes, and each box has a button for the keyboard.
- The box layer is a sibling of the drawing, because Excalidraw's React root clears its container on first render.
- Mermaid parses before it renders, because a failed render leaves its error diagram in the document.
- A box's hover ground is drawn with the node's `color`, because Mermaid's id selector outranks class rules.
- Pie slices are opaque, because Mermaid's 0.7 dulls the Pad colours.
- A diagram's SVG is inserted as is, because Mermaid's `strict` level has sanitized it.
- A pan-zoom library cancels its own press, so focus is taken in the capture phase.
- The editor's first focus puts the cursor in a leading block, so only the user's key or pointer opens its text.
- A clicked selection is restored until the first input, because Chromium may still hand ProseMirror its own caret.
- ProseMirror writes its selection before focus, so Chromium has no caret of its own to adopt.
- A block that opened its text on this click has already left the DOM.
- Editor controls stay outside the reading column, because nested node bounds can cover another list after a scroll.
- Destroying an editor during create schedules a retry that can outlive the DOM, so destroy waits for create.
- Crepe's indent plugin turns Tab into spaces in every block, so only code keeps it and Tab can leave the body.
- Crepe separates a format marker's newline, and keeping it adds a blank line on each save.
- Milkdown drops a final empty paragraph, so one is appended for an emptied document to serialize.
- Crepe's table has no colgroup, so one is added before column resizing, or the drag preview writes into the table body.
- The table block's Vue app replaces its `table` element, so the widths are drawn again, and resizing is installed once per editor.

### Rail, focus and overlays

- A tree change is applied at once when it adds or removes a row, and a task later when rows only move, because a Solid 2 deferred read of a sync source is immediate.
- A tree redraw that leaves its basis unchanged keeps the items, and a key press builds pending ones first.
- Rail launches are sent in the order fired; one waits for earlier sends, not their answers.
- A fold pair is recorded after both land, so the effect they rerun does not read half a fold as a hand change.
- The row step is measured by a probe element, because `--rail-step` is a `calc()`.
- Arrow keys work after a click that left focus on the page body, because Ark's tree walks only from a focused row.
- `⌥` arrows are kept from ui-sdk's tree, which would collapse or expand everything below the row.
- The row focus is tracked by `focusin`, because ui-sdk's tree reports only keyboard moves.
- Select-all clears when every row is already chosen, because section and fold branches are never chosen.
- A macOS Ctrl-click opens the menu without focusing, toggling or opening the row.
- A removed row's focus is remembered, because ui-sdk's tree has already moved focus to the parent when rows settle.
- Restoring the selection does not scroll before the window has placed focus.
- A Mode or Workstream dialog returns focus to its row itself, because the Rail unmounts the dialog at once.
- A created Mode's id is kept as a draft revision before it settles, so a retry resumes it.
- A Mode save with an unknown outcome leaves the button disabled, because a second send could save it twice.
- A move is chosen in a microtask, after the picker unmounts and before the move takes focus.
- An Agent's Todo control follows every value of a record, because completion is also a revision.
- An empty `title` ends the row's native name at its Todo control, which has its own tooltip.
- The owner picker hands over to `New Workstream…` only once it has closed, and only for the target it was chosen for.
- Opening a comment thread marks it read, and a new read replaces the one in flight.
- A comment field is focused from an effect that runs after the template has set it.
- The live region for comments stays mounted and empty, because it announces only changes.
- A Todo row leaves one round after its lists change, so the focus move waits a microtask.
- A leaf that becomes a branch draws a second row, so the first row's cleanup must not remove it.
- A row's position includes its slide or drag offset, which `offsetTop` cannot tell.
- A removed Delete button can lose focus before its reply closes the Drawer, so Close takes it.
- A first Todo body save replaces Add notes with prose, so focus is restored after it.
- Capture reads its open request again after mount, because the request can predate the dialog.
- Escape in a Todo body listens ahead of the editor, because Crepe closes its block menu on key down.
- Owners are read once per Rail, because rebuilding them per row took 7 s on 200 Todos.

### Frames and motion

- A walk row gets a tooltip only once its title measures cut, so the first render builds none.
- A walk takes focus back after Back leaves it at step 1, and focuses after the step has painted.
- A walk's first step is not scrolled, because writing `scrollTop` forces a layout during the open.
- A walk step moves on Motion's `x`, because a leftover `translateX(0px)` made WKWebView draw it black.
- The Todo Drawer's first frame holds its buttons and triggers without tooltips or machines.
- A view cut skips the transition after one frame, and focuses in a later task, so the hold stays under 50 ms.
- A finish fill installs its transition before the new scale lands, and CSS events release it without a timer.

### Settings and styles

- Settings asks for models at each opening and keeps the last answer while closed.
- An appearance choice shows as clicked until its save settles.
- A phone code lives 30 minutes or until used; the Mac then drops it.
- `terminal/styles.css` keeps `styles.css` in its name, because `vite.config.ts` loads only such files.
- The Terminal's top inset is fixed and every control over it lies within it, so the Terminal never resizes.
- A Terminal column stays clipped through a slide, because a scrollbar would cost a row and resize the Terminal.
- The top padding sits on the emulator element, because FitAddon subtracts that element's padding only.
- The repeated `.xterm` class outranks the lazy `xterm.css` whatever order the sheets load in.
- The emulator's textarea is invisible but carries the click target states.
- A play mark shrinks to the space before its command, so it covers no glyph.
- The Terminal's native menu reads a hidden text range while xterm paints the visible selection.
- A picture element takes no pointer, so selection and links under it work.
- A hidden Pane is moved off screen, which pauses xterm's renderer and keeps its size.
- A dialog opened from Settings stays under it, so row painting stops at the dialog.
- The action caption font does not reach the Machines page and Add dialog buttons.

### Test support

- The fake App answers a Project's empty reads and fails other methods with `METHOD_NOT_FOUND` until a test installs a handler.
- A fake platform event reaches the page in its own task, so it has applied when its call returns.
- A fake refuses a grouped read with no `group` for an Agent with no Worktree, so a caller that omits it fails.
- Pad and Todo fixtures load the editor first, so its cold load does not count against a test's 5 s.
- A test flushes a field's pending update before typing, or the update writes the old value back.
- ui-sdk swallows the click after an outside press, so a test clicks what lies beneath first.
- jsdom draws no Terminal, so the Terminal preview fails in tests.
