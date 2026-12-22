# Why the terminal, keys, Bubbles, performance runs and App tests are built as they are

Status: Accepted

## Decision

Each line is a choice in `apps/desktop` that the code cannot explain by itself.

### Copy guard

- Word-for-word labels may be longer than three words and use otherwise refused words only where a scenario or the owner ordered that exact text.
- The copy guard leaves syntax and binding resolution to Babel and describes only copy policy.
- Tests never make a copy entry reachable, and unused entries cannot keep a dependency alive.
- Moving a definition must not change which duplicate owns its exemption.
- The type checker owns chip text; the guard owns the string-typed shortcut attribute it cannot check.
- Copy selectors stay inline so the guard can inspect every registry lookup.
- Saved shortcut defaults and reservations belong to Settings, so interface call sites cannot type physical presses.

### App configuration

- The socket path limit is what macOS holds in a socket address, less the terminating NUL.
- The restart-mode wait covers the Daemon's own start, ready, receipt and post-Enter waits plus a margin, and project start waits through the App on it.
- Each reopened Daemon gets a fresh socket path so old and new never share one, and a path over the limit is refused before the Daemon is asked to bind it.
- Overriding only the data directory leaves the macOS single-instance socket shared with the installed App, which can consume the launch and exit 0.
- A source build's identifier stays bounded for the socket path and repeatable per build and profile, so reopening a profile finds itself and never another run.
- An installed build ignores every variable that points at a checkout, and source builds never open Stable's data folder.
- Resolving the native App folder must not replace an explicit data override or restore that override's saved Projects.
- From Finder the login shell's environment is read before any thread starts, because reading it sets the process environment.

### Project task

- Daemons start one at a time so two never take the same run number, and a failed attempt leaves the number for the retry.
- The exit watcher holds a weak sender so it never keeps a closed Project's task alive.
- A Daemon that exits for an update is signalled and has no exit code, and no recovery follows because the App is leaving.

### App shell

- The fold helper loads after mount so Motion's layout projection stays out of the entry bundle.
- Crepe owns its selection while a formatting control runs.
- A failed Dock badge, alert or menu bar call is not the user's to act on, so only the log holds it.
- Display demand must not turn on the Worktree polling cadence.
- A lazily loaded module can arrive after the App has gone, and a gone App watches nothing.
- The Rail bar tabs open through their own click, so counting their press as use would let that click close what it just opened.
- The Toast queue is passed to the failure lines because the component that provides it cannot read it from context.

### App seam

- App seam types are written by hand rather than generated from Rust, so the adapter parses every answer.
- The adapter trusts the type argument only for Daemon calls and subscriptions, whose types are generated from the Daemon's Rust types, so a mismatch is a contract bug.
- Unknown or malformed error data cannot authorize Event recovery, and only a typed refusal proves a remote mutation failed.
- Foreign reads retry on a fixed budget no caller can change, and a TypeError is normalised because the retry library otherwise retries only network ones.
- A listener registration is retried like a read and reports exhaustion once, since no caller can act on it.
- Tauri types the drop point as physical pixels but macOS passes CSS pixels through unscaled, so only other platforms divide by the pixel ratio.
- Window material is revealed only once the native window confirms it, so a missing capability stays opaque.
- The App takes no screenshot for feedback, so macOS asks for no Screen Recording grant.
- Raw Terminal bytes arrive as buffers and pass on unchanged; only a gap is a JSON message.
- A save-failure line names what is unsaved and what to do, and the cause goes only to the log.

### Bubbles

- A Bubble's failure shows as a toast so the Bubble keeps its size and place.
- A Bubble not yet placed is not viewed, because its stored place may fold it.
- Listeners exist before pointer capture so an early blur is heard, and window listeners still follow the pointer when capture is unavailable.
- Bubbles sit in the browser top layer, ordered by the last show, so no z-index ranks them.
- A default place is stored when first shown, so later changes never move the Bubble, and only after the layer excludes the resource strip.
- Selecting an Agent row folds every Bubble so none covers the output it selects.
- After the Daemon exits, the last readable screens keep their place until the view ends.
- An acknowledged opening survives lists that do not include it yet.
- A saved place is not replaced with fallback geometry before layout exists.
- Controls can reach outside the Terminal bar, so the bar and its portalled tabs own the edge.
- The layer measures again only for a new bar or edge, because measuring forces layout mid-task.
- A later pointer press supersedes the focus a tab queued.
- A Pull crossing a Terminal keeps its move and release away from that program.
- A hidden Bubble cannot take focus, so focus waits for the next flush.
- No Bubble chord acts under a modal layer or the name editor, and a held key repeats nothing.
- Focus landing outside the Bubbles minimises them all, so the focused control is never under the top layer.
- Bubbles are keyed by id so a refreshed list never remounts one and drops the emulator's focus.
- Portal children stay alive while the tab host is absent.
- Model reads lag writes until the next flush, so a handler that writes and reads in one turn builds on what it last wrote.
- A reserved key stays with its listed Terminal so a keyed list never remounts the Bubble.
- The connection owns App and Rail recovery, so a removed Bubble hands its failure to it.
- Removal retry starts from the original close control so focus lands where it normally would.
- A Terminal's failure leaves with the Terminal except while the Daemon has exited, and each failure is one object because it is handed over by identity.
- A keyboard step, padding and minimum size follow the space tokens and the default text grid.
- Saved places survive a webview reload but not the Daemon.
- The stylesheet keeps "styles.css" in its name because the Vite config loads only matching CSS.
- The dim is drawn on the centre column rather than the native backdrop, which always spans the window, and leaves the hint line undimmed.
- The Bubble's bottom cap matches the drawer radius so corners stay crisp in both renderers.
- The cell the Terminal fit leaves spare is painted as Terminal ground.
- The tab row keeps full height because a scrollbar would cut every label.
- A plain Terminal has no readable state, so unseen output is one quiet dot, never a state colour.
- The rename field keeps a hover and pressed rule that paint nothing, because the interface checks treat it as a click target.

### Bubble rename

- The naming library blurs before reporting the edit change, so cancellation closes through that callback.
- The naming library ends an unchanged edit without committing it, so Enter still settles a restored draft and reports a moved original.
- The settle helper refuses cleanup registration, so the listener is removed by the cleanup it returns.

### Bubble tests

- Fixtures stop seed restoration and a selected Agent's Pane from taking focus, which would minimise the Bubbles under test.
- jsdom has no layout, so the fixture gives the layer a fixed test pane unless a scenario measures its own bar.
- Output emitted before the stream attaches is lost by the fake, and output before the screen is read counts as part of the screen.
- Output marks only the tab of a Terminal whose owner is not a Workstream child.
- Ask and Switcher fixtures each supply their own key codes, so their duplicate exports stay.

### Waiting for frames and observers in App tests

- Bubble refitting only needs to be notified, so the stubbed observer can ignore jsdom's missing layout.
- Bubble folds observer notifications into one refit on the next frame, so tests wait a frame.
- Bubble drag and pull apply pending geometry in an animation frame; drag applies the last place at once on release.
- ResizeObserver delivers geometry before the next paint, the frame flushes a hidden Shelf before showing it, and Pane refits a frame after settling.
- A Shelf maximise changes width at once with no layout motion and relies on the browser's observer, which jsdom lacks, so only a repeated fit can be caught.
- jsdom never fires the Shelf's transition end, so the test settles it by hand.
- A Terminal pane's first snapshot reflows once by itself, so resize counts start after it.
- The Shelf frame's last write is asynchronous; clearing storage first would let it land in the next test.
- A save queued as a test ends lands after a clear that does not wait for it, and would leak into the next test.
- The opening queues its refresh synchronously after consuming the acknowledgement.
- Starting a Door refreshes the tree after its reply, so the live row is what shows that reconciliation finished.
- The New Terminal control re-enables only after opening joins its Rail refresh.
- Bubble focus is queued in a microtask after list reconciliation.
- A chooser's focus frame and the owner's microtasks must finish before focus is read.
- Milkdown reports ready through its create promise, and the toolbar exists before the editor takes focus.
- An answered confirmation's continuation and writes settle before the next action reads them.
- The producer of idle evidence chains sends on a microtask so event snapshots precede the asynchronous IPC.

### Ui-sdk layers, focus and pointer quirks

- ui-sdk's layer stack prevents Escape at the document, after the terminal has had the key, so the terminal's turn is the target phase.
- ui-sdk binds a Panel's layer in the effect after its first render, so a shown Bubble already takes the next press.
- A closed Tooltip keeps its words hidden in the page, so only shown words count.
- ui-sdk renders a popup beside its trigger unless given a container; the menu mounts in one so its top layer is no DOM descendant of the Drawer below.
- ui-sdk returns a programmatic picker opening to whatever had focus before, so tests open it by key from the focused trigger as a person does.
- A Select takes focus on opening and returns it to the trigger; it is not an appearance path.
- Ark's dismissable layer registers a tick after its surface mounts, and the focus trap deactivates a tick after it closes.
- jsdom has no layout, so Ark's focus trap finds nothing to focus unless every element reports a height; stub it once at the top of a test file.
- jsdom lays nothing out, and Rail reveal Tooltips check that the opening pointer lies in the row.
- The focused row's open Tooltip takes the first Escape, because Escape closes only the newest layer.
- A peek slides in without taking focus, so focus stays where it was.
- A jsdom window is 0 px wide, so both its edges are at x 0.
- Each new floating surface gets its own row in the Escape table.

### Browser and macOS event behaviour

- macOS sends the pointer press and the context menu both on button down, so tests order them that way.
- The browser synthesises a click for Space without another pointerdown.
- Keyboard activation of a button has a click count of zero, which is how it is told from a pointer.
- The browser sends keypress to whatever holds focus once keydown has run, so keypress targets show where typing lands.
- A media change arrives outside any owner, and its update settles before the next one.
- Repeated key presses may arrive after focus moved; they must not switch it back or reach xterm.
- The tab rename field owns the Bench key and must never be taken for a Terminal tab.
- A dense sibling holds private Terminals that are not eligible from the runner.

### Rail and Shelf test fixtures

- Rail right-click cases supply their own tree and Terminal list, with no seeded Shelf.
- Right-click tests mount the whole App because row-only fixtures miss menu activation and Bubble restoration.
- A pull keeps a deliberately saved rectangle; a fresh default would need a rendered observer.
- Tests join the Rail refresh after an acknowledged Terminal focus before opening another.
- Shelf loads Todos lazily, so shortcut tests import it first to avoid racing the module fetch.
- Each leader press changes focus, so each case starts on a fresh App.
- Terminal tabs publish focus changes before the next paint, so the settled mode is read a frame later.
- The Shelf unmounts a tab it leaves, so a Pads owner has no Triage toggle.
- Removing an Agent asks nothing, so confirmation and remove-chord probes use a Workstream with a running Terminal.
- A free root Agent needs another Workstream as a Move destination.
- Shelf action cases need only their rows and one assignable Agent, not the large stress tree.
- The Notes tab lists no other Pad until its count line opens the search.
- A leaked key must reach the real path from Pane input to Terminal write.
- A role query computes every name from computed styles, which cost seconds on a loaded runner, so Settings buttons are found by caption text.
- The hint line follows focus a microtask late and Solid draws at flush, so tests flush first or the press replaces the button under the click.
- The first mount warms the module graph and document and is not a sample.
- A small seeded generator lets a failing order be replayed.
- Seeded overlay tests force the overlay at the acceptance viewport despite the wide window's reserved mode.
- Seeding a small fixture first avoids mounting and discarding a full App.
- Each Shelf browser test file starts its own App server and browser once, so the sequencer can give each file its own shard.
- The overlay control probe needs no owners or attention rows.
- The rotate-Bench chord opens a closed Bench or a peek; an open one closes by its head's Close button, and the chord does not move focus to the Bench tab.
- Resource polling and remounting the Pad reader do not resize the Terminal.
- Age cases use local date constructors to exercise the App's local calendar.
- Native confirmations are observed at the App seam, never as a web question.

### Attention owners

- Each owner counts once, its label and glyph being one presentation; aggregates are separate owners even when they show only a number.

### Browser test driving

- One CLI connection runs the three setup commands in order and stops at the first failure.
- Starting a recording creates a new browser context and drops media emulation, so a restart records the dark context.
- A Pad with text opens as its walk, while an empty one opens in Edit, where the editor's own initial focus is what is proved.
- A Pad in the centre has no Drawer to close: the Bench rotates beside it and the Pad keeps its draft.

### The key sweep

- A new Agent ends what Forward would reopen, so the sweep presses that chord last.
- Every modal or field a probe opens must be dismissed or closed before the next probe: the leader, Ask bar, capture field, mode dialog, spawn prompt, Feedback form and Switcher would each swallow later probes.
- Only prompts the sweep opened are dismissed, because Escape beneath Help would close Help.
- A dialog acknowledges its controlled opening before its field can be dismissed, and a mode key with no spawn capacity opens nothing.
- The App view must close before the next scope probe, keeping its original focus.
- The calls being compared start after the selected Terminal has attached and asked for its screen.
- The map chunk loads on idle and must be in before the sweep, so the map mounts in place as on the Mac.
- Arrow keys are probed with the command key alone because Terminal tabs bind them with other modifiers.
- The tree types ahead on Option and a letter, which a Mac turns into another character; select-all is no chord with one row selected.
- Rail chords bind only while focus is in the Rail, and some bind only on a focused Mode row or a root Agent with a destination.

### Keys, hints and chord table

- Terminal undo stays native, and the quick-open chord reaches the Terminal while a Project is open.
- Terminal Find has a menu entry but no working key yet, so Help does not advertise it.
- Hint rows are rebuilt on each call, so the memo holds while they read the same and registering a key elsewhere rebuilds no hint.
- Fitting the hint line reads layout, so it waits for a frame instead of lengthening the task that holds a cut.
- Focus events settle in a microtask, when the active element is where focus went.
- A confirmation opens a tick after its key runs, so whether one is awaited is read after that.
- The Rail and focused rows bind arrows and move keys themselves, so Help names them with no press for the chord probe to compare.
- Help follows the logical question mark, not a US-layout physical chord.
- The Triage entry chord sits past the four hints a Shelf row shows, so the mode's own line lists it.
- A tab binds its close keys itself, so no App chord, Help row or action lists them.
- Quick add is not recordable because it reads its own setting.
- Chord text is read through getters so Help, hints, the key handler and recorded keys all see a saved override.
- Leader short labels exist to fit six keys on one header line.
- The Rail matches logical letters, which also covers events with no physical code.
- A modal leaves Escape and Tab to its Dialog.
- The layer count changes as layers register and leave, so effects that read whether a modal is open rerun.
- Key owners are captured before a modal moves focus.
- The webview does not focus a clicked button, so a click can leave focus on the body.
- Space presses a focused control, so it only counts as typing from the body.
- The library behind the Rail cannot switch off type-to-find, so letters must never land on list rows.
- A stray key moves focus during keydown, so the browser delivers the key itself and IME and dead keys arrive whole; it is never re-sent.
- The stray-key listener must run first because a tree row's handler would cancel the press before the browser delivers it.
- The covered row chords have their stranded-click cases in the Shelf and Rail stranded-key tests.
- Triage chords bind only in triage mode, and entering it needs the Shelf focused.
- A letter that would be found by type-to-find is chosen to prove that it no longer is.

### Appearance focus

- Appearance focus belongs to the action that asked for it, never to a later reply or mount.
- Any focus choice invalidates it for good, even a trip away and back, and choosing invalidates older requests before an asynchronous destination has an element.
- ui-sdk dismisses an outside press from a window capture listener that runs before any document one, so a close that queues focus gets fresh permission only if ours sits there too.
- Library focus callbacks cannot all be cancelled, so their owner dismisses a stale appearance through its normal control before the callback finds an input.
- Region focus is kept right after the Drawer closes, which can happen before the deletion event drops the row.
- A leader test fixture mounts no leader, so it arms the wait itself.

### Copy check exemptions

- Strings listed as structure are executable values or diagnostics the App never shows, not copy exemptions: layer discriminants, Agent tool names and field selectors, statechart layout options and SVG path data, console-only and development diagnostics, physical key codes and registry key names, Solid and ui-sdk wiring values, and media queries.
- A package module such as an icon named copy is no surface's catalogue.
- A value that is only compared or tested picks what shows but is never shown.
- A JSX attribute value shows only its own text and UI attributes.
- Pad Markdown wrappers and the For Agents fold are markup delimiters whose contents are checked; the tests for this separate markup from authored words.
- Font loading calls consume CSS font syntax, and Solid splitProps key arrays select properties, so neither is copy.
- Native menu producers pass catalogue labels through unchanged, so only their authored titles are inspected, never ids or supplied names.

### Core failure words

- Coded Terminal host failures are shown in App words with no host name, code or hint.
- The Daemon puts the code at the start of the message, sometimes after a machine prefix.

### App startup

- Stylesheets load first, before any component imports its own.
- The one stylesheet list is shared by the App and the test harness so a new sheet reaches the App, Captures and Checks together, with ui-sdk first.
- Surface sheets load last so a surface's resting look never waits on another surface's chunk.
- Native preferences open before any App surface or editor mounts; the Fork colour needs no other step, so both start together.
- Perf workloads are excluded from normal bundles by build-time branches, and idle never imports the typing and frame drivers.
- The Switcher and switch marks exist only in perf builds and are read from the window.
- The capture panel never initializes storage, opens Projects or mounts a second App.

### Perf clocks and reports

- An empty calibration intersection exposes clock drift instead of manufacturing precision.
- The workload description holds no random seed or wall time.
- Fixture Todos form two groups, each with a three-level branch and a sibling for reorder.
- Only the isolated measurement Project is writable; user items are never adopted or erased.
- The fixture is read back through the public seam because an acknowledged write alone proves nothing.
- Percentiles use nearest rank, the same rule as the Rust perf crate.
- Daemon marks are calibrated before any cross-clock subtraction.
- Duplicate key identity is ambiguous and cannot give a complete chain.
- A keystroke's encoded mark includes waiting for the previous reply.
- A dropped warm-up key still counts as dropped though its latency is excluded.
- Warm-up keys are discarded so first renders such as font load and glyph atlas do not count.
- Keys are spaced unevenly so their phase against the display frame varies, and a time budget lets a run of drops still report.
- The start test builds the merge base's parent, which in CI is the main side of the tested merge, and builds production libraries because the test environment would bundle development ones.
- Start targets are reported, never failed on.
- A frame pass covers scheduling only, never presentation.
- Event Timing is paced by presentation but cannot stand for the driver's frames: it reports only trusted input and rounds to 8 ms, as coarse as a 120 Hz period.
- Style, layout and paint are recorded together as one update stage and not displayed.
- Sample windows use epoch time to align with a separately recorded native trace.
- A webview that stops delivering frames would leave the run silent, so a wall clock bound ends it.
- The journal's frame is the first after the input, and an action with no input event counts from the call that fires it.
- A frame is the 16 ms budget; jsdom's DOM cost says nothing about a browser's, so frames are counted rather than milliseconds.
- Idle evidence times are renderer monotonic, separate from native receipt time, and the parent prepares the isolated Project.
- Perf build tests share builds across cases, keeping App modules' production transforms but leaving installed dependencies out, because three full bundles took 43 s in CI.
- A normal bundle must not contain the switch probe string.
- The setup timing sample begins 100 ms after the first recorded callback, past a simulated 237 ms setup.

### Perf frame and motion journal

- The timings follow the native performance protocol in the motion doc.
- A memo records a preference switch only when the value changes.
- The first value is setup, not a switch; displacement is sampled in the update of the shared source, before a later frame reaches the endpoint.
- A frame from before another source change or sample cannot stand for the movement just before the value was replaced.
- A missing target ends a run at once so the report is invalid rather than skipping it.
- Reduced motion has final geometry, not interruptible displacement; the source is read per segment because a switch can settle the one before, and that completion criterion is kept as it happened.
- A jump to final geometry shows no interruptible half-displacement.
- Displacement is read from geometry or offset, never from animation progress or time, and before the shared source cancels loops.
- A frozen arc or opacity fade is not a moving glyph.
- Only the sorted-list owner's two translation endpoints count as row displacement, not fades, loops or multi-step keyframes.
- The requested style is read before the next-frame animation observation, or a first Shelf close has no animation yet.
- Observing activation sends no input and takes no focus; it captures before propagation, and native dispatch may run microtasks between listeners, so a task reads the owner afterwards, Solid delegation included.
- Time alone cannot authorize a reversal: the geometry observer owns readiness.
- The old disabled frame cannot stand for movement just before disabling again when no frame saw the enabled source.
- Native input is delivered at the event seam, and the owner's state change decides whether the phase completed.
- Drag input comes from the Mac observer, never a synthetic driver, and the drag owner receives the release before the public readback.
- Todo drag writes are asynchronous.
- Setup opens Todo groups through their disclosure controls so it keeps their state owner and nested actions reach rendered rows.
- Press targets must be on screen before sampling, so a missing one is a named error rather than a silent invalid run.
- Todos created for the driver are moved home, because a homeless one gives a selected Workstream's Shelf no row to press.
- Cleanup never deletes an unrecorded row or silently adopts changed data, and restoring order is preparation, not a measured action.

### Perf keystroke run

- The Terminal program prints ready once its tty is raw, so no key lands in a line-edited tty.
- The typing bound leaves room under the runner's limit for a slow machine, so a run that drops every key still reports.
- A report is a few KiB, and one large write into a busy tty is the likeliest to be cut short, so it is chunked.
- Every setup step is bounded and names itself, so a call that never answers still ends in a report line with its cause.
- Animation frames take about 8 or 17 ms at full rate and far longer when throttled; a window drawn at no rate gives none, and the run must say so.
- The timer's smallest step is 1 ms in WKWebView.
- The native surface takes the synthetic keydown alone; forcing keypress would let xterm write the same identity twice.
- Typing goes into the reporting Terminal, since an Agent's xterm input can sit earlier in the document.
- The shell may split the ready line anywhere, so its preceding newline is retained without buffering unbounded output.
- Readiness comes from the retained log, decoded apart from the live stream so overlapping bytes cannot splice a false line, because a screen snapshot may have scrolled past it and a folded bubble may not parse live output.
- Focusing an Agent folds a shell bubble and pauses its parsing, so the shell opens only after that input exists.
- An opening Terminal wears a placeholder key until opening answers, and only a listed id is accepted by the Daemon.
- A flood producer counts raw bytes without draining an endless log and is silent only after a whole window with no new bytes.
- The display period is sampled before the flood because a live producer can starve drawing.
- The Switcher seed adds a second shell Terminal so a step always has one other than the last picked.
- A flood build keeps its one question, so only the idle build runs the Switcher loops.
- If setup fails before a bubble exists, a run-owned Project shell reports the step without starting an Agent.

### Perf switch and start probes

- The switch probe starts before the App mounts, because the key registry stops the chord and a later window listener would never hear it.
- It only reads the DOM, so an entry that brings no Terminal of its own ends as a dropped sample.
- The Terminal shown before a switch must not satisfy the wait.
- The probe reads the open chord from the registry so a rebind moves it too, and arrows to entries as a user does since a highlight lands after its keydown.
- Each start surface opens the way its list listens, by click or double click, dispatched in the page so no DevTools round trip is timed.
- The merge base may list Pad rows at once while the head needs the count line opened.
- The surfaces share one page start, so one load reads them all, and load order alternates so neither side always follows the other's close.

### Perf setup tests

- Seeds hold no Todo, Pad or Status stores, so only Rail writes are tested.
- Readiness tests drain DOM and read promises without advancing the setup bound, and complete an empty write first because its callback acknowledges all earlier output without counting as echo.
- One older write holds the production queue, so a key cannot encode until its reply.
- A dropped identity's late echo cannot finish the next key, though both look alike.
- Setup must read the log because a screen snapshot holds only the tail of the stream, and incomplete retained output cannot be joined to the overlapping live stream.
- Incomplete readiness is observed across untruncated reads while the emulator callback stays deferred, and a later parse of the same emission cannot continue the workload again.
- The clock mock ticks like a high-resolution clock while fake timers control the typing deadline.
- As in xterm, the input exists as soon as the host is prepared, before the open call answers.

### Scrollbars

- xterm owns a virtual scrollbar with no scroll-only hide delay, so the App keeps a timer only for it and hover never overrides no-overflow.
- The scrollbar library's in-host mode wraps children in a viewport, and Solid inserts later children outside that wrapper, so each Solid host is its own viewport with bars in an external slot.
- The slot is placed against its own containing block, so a fixed dialog host still gets its bar on its edge and nothing re-places it on scroll; the library owns visibility, drag, geometry and idle delay.
- Rail and tab strips keep their explicitly hidden bars.
- A drop only records changes and the rescan runs next frame, once for all of them; a closed layer must not leave a slot for a frame, so pruning is immediate.
- Records from inside a Terminal move no tracked bar.
- Textarea values bypass DOM observers, and forcing unchanged geometry would move sibling thumbs on every keystroke of a fitting draft.
- Native viewports keep their content and input, with library thumbs in overlay slots inside the scrolling content, so no gutter is reserved and ancestors carry host and bar together.
- The library's sheet may load later and reset its variables, so our compound selector outranks it in any order.
- A hovered thumb stays visible after auto-hide, only an active drag outlasts the idle delay, and removing scrollback hides the bar at once.

### Scrollbar browser guard

- The scenario explicitly asks for these geometry and scroll-offset guards for every scroll area.
- Each named area is the only scroll host among its siblings, so the slot beside it holds its bars.
- Seeded views rarely overflow, so each area is given room to scroll; a reloaded page keeps the old pointer, so it re-enters the area from its corner.
- Track and thumb run their own visibility transitions, so the thumb takes the pointer only once all three show.
- A thumb covered by another element cannot be dragged, which is the failure the owner reported.
- Every listed area must be proved and all failures are kept, so a skipped area cannot pass; the Rail hides its bar.
- The plain page is used where the dense one outlasts the click timeout in WebKit; the Rail icon needs an owned-changes read and a status nudge, the changes view needs a module chosen, and a page without the App entry must load sheets and scrollbars itself.
- The library lets an area scroll only after measuring, and a hidden-overflow area is scrolled by code, never by wheel or drag.

### Bench layout guard

- The scenario explicitly asks for this one viewport geometry guard.

### Shelf behaviour

- Delete focus returns to the opener while it lives, else to a Shelf control, since the deleted row's button is gone.
- A lost response can follow a committed delete, so it reads back before retrying.
- The group named like the scope has no header to walk, so its own groups stand in its place in the tree.
- Owner groups use the existing tree so explicit folds survive item refetches, and a list may keep finishing rows while its count already reflects the new state.
- A Todo filed before the first group mounts has already counted, so that group starts open.
- Newly revealed groups are appended and places held even when an owner's Todos change mid-drag.
- The group is shown before the next paint because a hidden Todo cannot take focus.
- Groups are keyed by id so a dropped group keeps its last value until its row goes.
- ui-sdk's tree presses on Enter and leaves Space unhandled without selection, which the disclosure button answers.
- The tab toggle decides what a press does, so the library's own press is stopped.
- A naming field can remove itself while handling Escape, and its original path still belongs to the Shelf, so that key must not close the fallback.
- Mounted lists register how to open a Todo or Pad through its Rail row, and the Switcher opens the Drawer itself when none is mounted.
- The clicked row is remembered while the webview leaves focus on the body.
- Selection uses identities, not positions, so it survives a refetch; identities are captured before a confirmation moves focus and buttons resolved afterwards.
- Each row tracks only its own selected state, so a pick re-renders only the rows it changes.
- The Drawer's size is read after the opened row has changed it.
- Frame calls flush first so each reads what earlier calls in the same turn wrote, and a writer passes what it wrote because reads lag.
- The shown position lags the open state by one frame while sliding in, and phase and exit retention change in one update so rendered never reads false between them.
- One open state and tab serve every Project, so switching Projects changes neither.
- A peek covers the centre while sliding back without reserving width, and a closing slide carries the full-width Shelf out before the width drops.
- A finished slide clears the animated flag so a later Project switch changes nothing from true.

### Button styling

- Five button kinds are defined in the design system, and every button takes its look from the one button sheet; components set only layout and, through the button hooks, surface, padding and radius.
- Buttons inside rows take no kind and are plain text on no surface.
- Action captions stay on one line at their own width while the neighbouring name gives way; buttons holding row content wrap, with 18 px lines and equal padding so rows sit 12 px apart.
- Keyboard focus shows the hover ink and no control draws a ring.
- Buttons answer with ink only, and a press dims it through opacity so coloured glyphs and filled controls dim too; sortable ends the press when a drag starts.
- Disabled buttons stay focusable so the reason can be read as their title.
- The strip edge cap keeps its opaque surface and its nested mark owns the ink tone.
- Native ticks and range inputs keep their own hit area.
- Content names, meta values and Toast messages are content, not action captions, so they keep the content face inside controls.

### Stylesheet constraints

- The disabled ink meets contrast on the page ground only, and the key chip fill is darker.
- Clear done stays above the full-row fold target.
- Hidden content must also suppress descendants that restore visibility.
- A filled Drawer item covers centre content and recovery while the Terminal bar stays reachable.
- Triage keys sit sticky after the rows so no row moves.
- The Shelf origin must beat generic tree padding even when tree CSS loads later, and nested Todo padding follows the tree step without moving the title edge.

### Shared mounts and cheap test setup

- Tests that only read state and toggle it back share one mounted App.
- A dense seed or a remount per case dominates run time (two full trees took over 15 s on CI), so tests mount only the rows and owners they need, or reseed one mounted emulator.
- Rows are disposed with the App together, so row registrations cannot each rebuild the native menu during teardown.

### What jsdom cannot do in App tests

- jsdom has no layout engine: tests supply window and panel measurements, or read overlay boxes from the style rules and Tokens.
- jsdom does not order animation frames like a browser, so tab keys that depend on them are proved in the browser tests.
- jsdom has no renderer to fire a render event; emulator tests watch the render service's synchronous request, or close drawing where only the buffer matters because the addon needs an opened renderer.
- xterm creates its selection service at open and needs only matchMedia from jsdom.

### Input timing in row tests

- Solid 2 rewrites an input's value on each spread update, so typing waits for the field's load to land.
- A push of one item kind does not reload the other list, so only the Pads run has an unrelated read to show for save acknowledgements; bulk deletion itself is owner-blind.
- A behind card in a folded failure stack is hidden from the accessibility tree; only the newest shows.
- A read can land empty just after a delete, so a group remounts folded and a new row is listed but not on screen.
- A filename pinned by a scenario can say real Daemon while the observer starts none.

### Shelf browser observers

- Each Bench-peek test file builds its own rig so it gets its own App server and browser session.
- Peek events are dispatched on the element so no pointer move surrounds them; the key is ArrowDown because a typed character goes to the centre Terminal first.
- A peek pass is one eval: a process per mouse move would not stay inside the dwell.
- A peek that already slid back must still fail, so the observer records whether it ever happened.
- Recording starts a fresh browser context, so viewport and media are restored.
- Pictures and Check readings are left to the design critic.

### Terminal browser observers

- A queued xterm render has run by the second frame; an intersection observer made after xterm's is told once xterm has been.
- Each absence check first shows the page can draw.
- Absence after a click is bounded by an observation window past the click-disambiguation timer.
- agent-browser retargets its input stream on navigation, not when recording creates a tab; its double click is a native two-click sequence.
- Device-pixel observers use the physical scale even with an emulated ratio, so launch sets both alike.
- Bands are read at ratio 1 (Linux CI) and ratio 2 (Retina).
- The pitch band and startup checks are the CI guards; screenshots are opt-in, and a pending receipt is captured without spending the font-readiness deadline.
- One surface of each kind stands for the shared unselectable chrome rule.

### Where Terminal state and listeners live

- A shown Project's pane stays mounted, so a tab switch moves no Terminal and replays no output.
- Hidden panes pause by attribute; removing it draws in the same task, so the first frame holds missed output (xterm alone would resume a task later).
- Focus asked on a tab switch waits a microtask for the pane's effects, and is void if the user moved focus since.
- An effect's apply has no owner, so emulators, listeners and replies take the owner of whoever created their holder.
- Scroll place outlives an emulator, so reading it never creates one, and it is kept across snapshot rebuilds until restore finishes.
- The Daemon holds each Terminal's output, so startup removes copies left in storage.
- There is one Terminal failure scope per Project: replacing a kind replaces its owned Terminal, while acknowledging still needs the original id and operation.
- A failure from the output subscription is cleared only by a new subscription; only user-started actions count as started.
- Only the App's own refusal is written for the user; other causes may carry platform internals.

### Preparing and fitting a Terminal

- A host that cannot be prepared does not block the launch: the Terminal fits once shown.
- Lazy loading, fonts and layout share one finite preparation budget across tries; cancelling answers at once, and a try that finishes late has no owner.
- Callers of preparation branch on whether the failure is an Error.
- Attaching is local and cheap, so a quick failure is retried by the read retry.
- A drag or Drawer or Shelf slide changes width every frame, so the fit happens once when it ends.
- The Terminal behind the Changes view mounts after the view cuts in, not in the click's task.
- A toast reports failures so the Terminal never changes size or place.
- A modal keeps its focus, and a still-mounted Drawer may cover the centre until its dismissal settles.
- Solid settles memos before effects, so the emulator is made in a memo to exist at the first at-bottom read.
- A card appearing or changing alters the Terminal's room without a window resize.
- Only a CI Agent's Terminal takes no input and no size from the pane.

### Sizes told to the Daemon

- Only a size actually sent is recorded as the PTY's; one that lands while the Daemon is down is sent on return, and a refused one is retried by the next host notification.
- Resize compares with the PTY's size, which a restore may have left narrower than the fit.
- The DOM renderer derives cell size from column and row counts, so a fit can propose one more cell; fitting again keeps one fit to one size.
- The selected face may change while bundled faces load.

### Output stream and replay

- Calls made before the emulator loads run in order, so replay and input keep arrival order.
- The output subscription is installed before the screen is asked for, so no byte falls between them.
- Small output events share one parse budget; one event per frame would stretch a burst over hundreds of frames.
- A parse cannot be interrupted, so chunks are sized to keep a typed echo waiting behind at most one.
- One chunk per frame capped a redraw-heavy program and trailed a wheel flick by up to 0.7 s, so a frame has a parse budget; a longer chunk still gets its own frame.
- A Mac flood trace spent 13 ms p95 from parsed to frame, so after the budget the stream yields to rendering; timer-only rests let several parses start per frame.
- A gap delivered during a parse has nothing else to start its restore.
- A shown-again emulator writes on only from a contiguous answer.
- A shell prompt printed while a command runs ends it without an exit code.

### Keyboard, pointer and clipboard

- Only one write is in flight because Tauri may reorder calls; what is typed meanwhile goes as one write.
- A browser fires keypress for Enter unless keydown was cancelled or an IME holds the key, so both events are refused.
- Option-Enter bytes are read by Claude Code as a new line; bare Command or Option with Backspace and arrows send Ghostty's macOS defaults.
- A composition belongs to one focus interval; clearing xterm's buffer stops a late commit.
- Edit > Copy arrives as a copy event, not a key press, so exactly one path runs.
- A dragged temporary file can vanish when the drag ends, so copies start inside the drop handler.
- A covering Drawer or view would otherwise lose its drops to the Terminal underneath, so the rectangle alone is not enough.
- A pending focus request is released without moving focus after a paste settles.
- WebKit needs a DOM range in non-editable text for Look Up and Services without Cut or Font.
- A right press is stopped before xterm reports it to the program, to preserve the selection.
- Link gestures are taken before mouse reports, keeping native selection elsewhere; the first click waits long enough to be cancelled by a word selection.
- A gutter click must not move the keyboard out of the Terminal.
- Capture reaches Bubble resize edges even when their handlers stop propagation.
- A mouse report in pixels is converted to the core's cell, the only size a program learns, so it divides back to the cell under the pointer; a restarted core answers with its own cell size until a viewer attaches.
- Protocol replies and alternate-screen wheel steps need no keyboard focus.

### Links, paths and program text

- Only a web link or schemeless path opens; any other scheme, javascript included, does not.
- A printed path that cannot open is logged, and the Terminal's own line is the one place that shows it.
- The public suffix list is a separate chunk, so a bare domain links once it loads.
- xterm hides buffer decorations in the alternate buffer, so link ink is screen-relative.
- Every scroll ends in a render, so one pass per frame after drawing covers both.
- Program label markup stays characters.
- The Daemon answers colour, DA1 and XTVERSION queries; a second reply would reach the program twice and name xterm.js.

### Play marks on printed commands

- Commands come only from the Agent's record, never from how the screen looks; nothing shows until the record exists.
- Marks follow the selected Agent, not each refreshed row, and ask once, after which the Daemon pushes changes.
- Marks sit beside the host, so moving onto one stays inside the region.
- A click runs the command in a shell the Agent owns; nothing is typed into the Agent's Terminal.
- Leading indent and prompt sign are ignored; a continued row fills the pane, so trailing cells are kept; a backslash chain matches the longest spelling, but a lone line beats a chain.

### Scrolling and reflow in xterm

- xterm's markers follow reflow, so saved places and selections use logical lines, not physical rows.
- A restored place finds the closest row matching its anchor, or the top if trimmed, without flashing the scrollbar, and falls back when cell height is unmeasured.
- xterm updates scroll dimensions on buffer changes, not on renderer swap or off-screen un-pause, so they are reconciled on every render, including redraw-only ones.
- Its pixel offset can disagree with the viewport row after a font change, so the origin is reset first.
- It syncs viewport pixels in its render frame, so scrolling earlier uses the old cell height.
- A fit rewraps unfinished output rather than truncating the cursor line.
- The padding cell left when a wide glyph wraps is not selected text.
- A write gap separates a replay from live output.

### Renderers and drawing

- WebGL is tried until the webview first refuses it; past its context limit the oldest is lost and that Terminal falls back to DOM.
- WebGL clips long shaped Arabic runs, so those Terminals use DOM for good, switched outside the render stack.
- Joined cells get a fake codepoint while single characters rasterize normally, so single characters are not joined, avoiding a missing glyph and a cache leak.
- WebKit keeps drawing buffers until canvases are collected and ignores resize on a lost context, so canvases shrink while the context lives; the shared atlas is freed by its last owner.
- A replay fills the atlas with glyphs long scrolled out, so it is cleared once writes go idle; the watcher holds the addon weakly so it can be freed.
- The WebGL renderer clears its canvas on resize and redraws a frame later, so rows are drawn at once to hide the blank frame.
- A shown-again pane draws now, past xterm's off-screen pause, or its first frame would miss hidden output.
- The addon is disposed while the renderer is alive because disposal requests a last refresh, and recreated after a snapshot resize so the old one never reads a reflowing buffer.
- DPR and cell metric changes redraw without host resize observers seeing it; a live redraw must not fit a mid-drag width.
- Only size, font, pixel ratio or renderer changes move the fit.
- Scroll flags are written only on change; the empty-screen row scan runs only while the buffer is one screen.
- The selection is repainted as a top decoration because WebGL blends it over cell backgrounds and inverse cells; a decoration that fails to register must not keep its marker.
- ASCII lines share one empty joiner result since xterm only reads it.
- Scrollback is capped so ten idle Agents stay inside the 150 MB budget under endless output.

### Fonts, theme and scheme

- xterm needs resolved colour and font values, not CSS variable references, and reads the scheme per Terminal so later schemes are not stale.
- Default faces load even with a custom preference so clearing it never fits a fallback; a missing asset still leaves the fallback stack.
- xterm caches cell metrics at open; changing its font option remeasures.
- Its inline background paint is removed each time so the stylesheet's background applies.
- The Daemon answers colour queries for hidden Terminals too, so it is told both colours, in six-digit hex since production CSS can shorten them; a missed send is cosmetic.
- The listener on provenance of user input uses xterm's synchronous flag, absent from its public data event.
- The public refresh waits a frame while the render service's synchronous flag does not.

### Terminal pictures

- A placeholder cell's diacritics name its row and column, from Kitty's published table; a run is one image id counting up on one row.
- The cursor moves past a placement unless the Kitty spec flag says not to.
- WebKit keeps decoded asset images cached after the element goes, so each path is read once into a blob URL revoked when its last element leaves view.
- xterm stops placing decorations in the alternate buffer, where fullscreen programs draw, so pictures are placed there separately.
- A placeholder glyph paints up to two cells to the right; only blank ones are covered.
- One layout read serves every slice in a task.
- A replay writes every frame, so the viewport is then reconciled once per stream window and a picture draws only after staying in view across two passes.
- A snapshot lists referenced pictures before its screen is written so placeholders find them.

### Turns gutter

- Turns are xterm markers, so scrollback, resize and reflow move them.
- Strips sit left of the cell grid so they cover no glyph and columns are unchanged.
- The pass starts at the first Turn in view and stops past it, remembering what it drew, so cost follows Turns in view and unchanged views write nothing.
- Positions are percentages of screen height, and drawing runs on render, because reading layout on per-line scroll events forces layout during parsing.

### Test doubles and probes for the Terminal

- Flood tests start just after a frame and send more chunks per frame than it drains.
- The keystroke run watches parsed chunks, renders and renderer choice; other builds pass no probe.
- Only the measurement boundary is doubled in scale tests; real xterm owns DPR notices and redraw, and input arriving before a queued frame must follow that frame's resize.
- The fake fixture keeps no raw log, so only an unchanged cut can replay.
- A dropped image is copied under the same name, so framing is what the test can see.
- The Avoid words are parsed from the glossary the same way the vocabulary rule parses it.

### Window layout and motion

- The centre overlay is one step wider than the Shelf, ends where the centre begins and never covers the Rail.
- The window bar is 38 px by owner choice; Drawer and Help never cover it, and their layer takes no pointer.
- A closing Dialog keeps its own pointer lock-out.
- A collapsed Rail hides its one content box while staying mounted and keyboard-reachable.
- The resize edge stays above a resting strip; only a peek rises over the centre.
- A key fold settles in the cut frame instead of using the drawer duration.
- The resize edge takes pointer but no layout, and draws one accent bar instead of the library's bar and ring.
- The Rail toggle rides the sliding Rail, so it has no motion of its own.
- The Shelf draws its own hairline so it slides with it, and its hit area stays on the Shelf side, clear of the centre's scroll thumb.
- Columns keep their own stacking context so xterm layers cannot paint over the Drawer.
- Content starts below the corner close word.
- A filled item covers the centre only, or the whole pane of a maximised Shelf, and hides the Terminal without unmounting or resizing it.
- The centre widens when a close starts and narrows when an open slide ends; columns take the Drawer's width once, as width never interpolates.
- Drawer content stays mounted through closing, so the floor is not restored early.
- A Shelf fully under an open Drawer or centre item leaves the tab order once the slide ends and returns at once on close.
- A key-driven Drawer settles the whole layout briefly, leaving later Shelf actions their own motion.
- After the hold the first frame cuts once and only sidebars slide live, since a cross-fade would repaint the centre.
- Resource groups must fit the centre or end alignment clips their start.
- Markdown surfaces share one code fill and ink, distinct from the ground in both Modes, with no second fill inside a fence.
- Content stays copyable in read-only editors.

### Terminal tests

- Real DOM selection needs an opened xterm, which jsdom cannot give a WebGL context.
- xterm keeps no selection until it is open, and cannot open in jsdom without a matchMedia stub.
- The fake program consumes exactly the bytes the emulator delivers, with DEL editing one character.
- jsdom cannot open an xterm view, but an unopened Terminal still takes writes, which is what output tests call.
- The write attempt waits for the RPC before a flush releases the queued batch.
- The failing-subscription fake is read twice per refused call, once to test it and once to throw it.
- Output printed before the screens are asked for is part of the screen, not of the stream.
- The first render after output sets the scroll flags once; later scrolling changes none of them.
- Turn text is read only for Turns in view, and Turns are found by search, so cost does not grow with history.
- A test that reads scroll range stubs fixed cell metrics so xterm measures, renders and scrolls with real dimensions.
- The overflow payload is over 1 MiB yet under the 10,000-line scrollback cap, then cycles the alternate screen.
- Waiting for the first chunk to parse leaves the output pump waiting on the stopped animation frame.
- The scrollbar range must be right after one frame, before any scroll could correct a stale viewport.
- A renderer swap and a paused render service are both driven by hand: flush the queued viewport sync, deliver the canvas layout, run one frame.
- xterm resumes a hidden Terminal a task after a switch, so that redraw is what the first frame shows.
- jsdom does not evaluate the colour scheme media query; the explicit Mode selector resolves the same Tokens.

### Browser input

- agent-browser commands run as one batch, because one at a time they spent 330 seconds on CI.
- The agent-browser input stream is used where its mouse commands cannot: click counts at a point, including WebGL cells, and held modifiers.
- The stream is driven from a Node child process, whose WebSocket is not bound by the jsdom origin policy.
- The Overview reads no file, so a module is chosen to get a diff.
- Headless Chromium opens no OS menu, so the next key follows the completed gesture.
- Chromium on Linux keeps Ctrl+V for the program; its native paste chord is Ctrl+Shift+V.
- Chromium sends a physical Alt+e as plain e, so committed text is probed separately from the key.
- The fullscreen program under test turns on pixel mouse reporting only after the terminal core answers the cell size query with its own cell.
- The pixel program reads a report as Claude Code does: it divides by the core's cell size and counts from one.
- Plain motion only hovers; presses, drags and releases select.
- Antialiased glyph edges mean the farthest pixel of a glyph only comes near its colour, so colours are compared with slack.
- The painted-cell assertions on selection are commissioned by their scenario and reused across each placement and renderer.

### Terminal protocol and watching

- The Daemon answers colour and status queries in stream order, so an answer from the emulator would reach the program as a second reply.
- The emulator claims no cell size, Kitty keyboard flags or Kitty graphics, because it has none.
- Subscribing is a read, so it retries like one; the immediate first try counts as that read's first attempt, so a working subscription waits for nothing.
- Bytes missed between the stream's release and the watch's start count as unseen.
- A failed watch is only logged, because nothing in it is the user's to act on.

### App test setup

- An empty read record keeps the fake Daemon's Pads unread and above the folds; a Project with no record counts them read.
- A selected Workstream shows only its own items, so fixtures put theirs in the first one.
- The Rail has no Overview row, so a test clears the selection through the open Project.
- The harness loads the stylesheet list before any component imports its own sheet.
- Chromium has no native host menu or native question, so the harness answers at those boundaries with stand-ins.
- Lazy inspection queries are read once, because idle preparation runs in an effect that owns no computation.
- Tests that hold the page's microtasks flush Solid by hand, as a microtask would.
- The Project drafts authority is read during a component's render, the only time an owner holds the context.
- A Project's Pane stays mounted across switches, so its newest connection is the one its last Terminal saw.
- Controls a test fixture adds are kept outside the App so they cannot change its row geometry.
- Each test file registers its own teardown, because Vitest hooks are per file.
- A failed Remove shows only while its own row stays, so the row that leaves during a pending reply is never that one.
- The connected accessor is handed over unread, so the connection reads it in its own tracked scopes.
- Retry backoff is proven once with fake timers; every other test retries without waiting.

### Jsdom stand-ins

- jsdom has no layout, so tests stub scrolling, size watching, element-under-point, intersection, visibility and Range rectangles.
- A lazily mounted tab on a starved shard can outlast the one-second wait default, so the test timeout decides instead.
- Text queries ignore tooltips and announcer regions, which hold text no surface shows.
- Solid batches writes until a flush, which a browser does in a microtask; the testing event wrapper flushes before and after each event.
- ui-sdk popups wait on animations and use the popover top layer, neither of which jsdom has; an inline display stands in while a popup is shown.
- ui-sdk installs its input-modality listeners on first use, so setup calls it early or a first Tab reads as pointer input.
- jsdom has no inert property, which ui-sdk's exit writes.
- xterm builds an image canvas on open and throws without a canvas context.
- jsdom lacks ClipboardEvent and DataTransfer.
- jsdom evaluates no media query, so a test applies one by unwrapping the matching blocks and dropping the rest.
- A native host command lands outside any event the App handles, so its writes are flushed as between two host messages.
- ui-sdk and the drag library keep empty live regions, which are not notices.
- ui-sdk's checkbox and switch are buttons that state their checked value as an ARIA attribute only.

### Design checks

- Checks write nothing: hover, press and focus styles are read from the rules that would apply, never by driving the page into the state.
- Only Todo rows and their progress may use the longer completion motion.
- Stylesheet rules and computed styles are read once per check call, because repeated reads cost over a second under contention.
- Elements without layout and the one-pixel live-region announcer have no look to measure.
- Rules whose every subject is inside the terminal are exempt, as terminal elements are; quoted strings, attribute selectors and pseudo-class arguments do not place a subject.
- The owning stylesheet tells vendor rules from App rules, so no value, selector or colour is allow-listed.
- A nested rule with no parent reference still hangs below its parent.
- CSSOM writes a unitless zero radius with a unit, which the literal scan still permits.
- Chip side padding is judged apart, because judging all of it fails a chip that is on scale yet nonconforming.
- A slider thumb's inline auto margin resolves to the free track width, so it is no spacing value.
- jsdom resolves no variables and omits inherited custom properties, so they resolve at the defining ancestor, never at a descendant override.
- A gradient ground counts only as one full Token wash behind a leading mark; other paint geometry must not pass the contrast check.
- Text fields answer with a caret, so hover, cursor and pressed styles do not apply to them.
- A switch's hit area is its whole label, not its track.
- The first failing target reports all its faults at once, so one fix answers them.
- Computed shadows order colour first and expand zero lengths, unlike Tokens, so both are normalised before comparing.
- A line cut by an ellipsis is already bounded by its column, so it needs no measure limit.
- During a drag, a row's list position is its box less its translate, the placeholder holds the lifted row's place, and a row-sized gap is the drop room rather than empty spacing.
- A transition is read from rule text, because a variable shorthand reads empty.
- Geometry that follows a drag pointer is exempt from motion checks; authored state decoration is not.
- The flat tab's selected borders are balanced by spacers on the other tabs, so its footprint holds.

### Look and class scans

- Only App-owned class prefixes can be judged dead, because libraries emit classes no source spells.
- A dead class inside a negation or containment selector is still a valid selector.
- Dead rules are dropped only from the production build, because dev reloading adds classes after the sheet loads; they would otherwise be tested on every style recalculation.
- A time built from a template placeholder with a unit cannot be read by any scan, so it is flagged as a literal.
- A CSS-wide keyword hands the property to another rule, so it holds no look.
- A custom property is a definition, so it is flagged only when it holds a colour function, time or easing.
- An inline value ends at a comma or newline outside strings, except before a ternary branch.
- Stylesheets are read from App source, because compiled CSS prepends vendor roots and media blocks.
- Contrast is measured on composited channels, keeping fractions until luminance.
- Contrast tests read the real filter and variable declarations, so a filter no test names is still caught.
- Contrast reference values are worked from the grey on the washed ground, with the leading mark outside the label.
- Vendor selectors for widgets the App never renders are dropped, because re-matching them over a large Todo drawer costs style work inside its first open.

### Headless Chrome

- The mock keychain and basic password store keep macOS from asking for keychain access.
- The only supported fullscreen window is a 14-inch MacBook Pro below the camera safe area.
- The bundled agent-browser binary is called directly, because the npm wrapper costs 4 seconds per 20 calls against 0.16.
- Startup waits for page creation and attachment under one deadline, sized from the measured stall bound; later calls have their own shorter reply deadline.
- The Chrome executable is streamed once before launch, because large sequential reads beat scattered demand faults on a slow disk, without holding it in memory.
- A host session bus, a shared Crashpad config and per-user Fontconfig or cache paths can each block startup, so the child gets an isolated environment.
- Closing a DevTools pipe socket with unread bytes can reset it while Chrome lives, so the first failure is kept for later calls.
- On a failed reply, process state is captured before teardown, across all threads' children; a process that exits or denies inspection is reported without replacing the timeout.
- A lost reply must fail before a layout test's own budget.
- Teardown does not depend on the DevTools connection, and a failed startup must not leave Chrome competing with the next file.
- Chrome helpers write after the browser exits, so a non-empty temporary profile is left to the OS.
- Each observation owns a new tab, so no old document's pending calls follow into the next.
- Navigation is acknowledged before the document is replaced, so probing early can strand a call on the old one.
- A fresh runner's first cold start reads the browser from disk and can outlast the reply budget, so one warm-up pays it before tests.
- Browser tests report a missing Chrome themselves.
- A missing browser skips layout tests only off CI.
- A fake browser proves startup and reply failures: a short reply budget, a moved host clock, a stalled reply, a reset on one pipe, a lost reply pipe alone.

### App server and test scheduling

- Each App server has its own dependency cache, because servers sharing one delete one another's bundles.
- The dependency optimizer may still write into a server cache at close, so a failed removal is left to the OS.
- The keyboard observer's testing library is bundled up front so its first load does not reload the page.
- Under Vitest all files share one server, saving about 10 seconds of CI CPU per file.
- The App is compiled before a browser's readiness bound starts.
- Only runs holding a browser test warm Chrome and the App server, and a renamed marker module fails loudly rather than sending browser tests to the project that starts neither.
- The browser-test detector test builds its import lines from parts so that it is not itself detected.
- Capture observers gate on a lead or write each member's directory, so requesting one activates the group.
- A shard takes about its longest file or its summed file time over the files run at once, which is two, because files beside Chromium slow by up to half.
- Each file costs about two seconds of setup beyond its reported duration.
- Serial files run alone after parallel ones, so a serial second weighs more, a factor fitted on measured shard runs.
- Only the first shard installs WebKit.
- Every shard computes the same assignment from the same file list, a file longer than a fair share keeps a shard nearly alone, and a time budget below the slowest file rises to it.
- Heavy files run serially after App work, because in the parallel pool they timed out.
- Vitest orders by file size without an earlier run, which starts slow browser tests last, so longest files start first.
- The longest file sets a floor no split can lower, and most files need a measured duration because the rest weigh the median.

### Real Daemon fixtures

- Workers serialize the build while a fresh toolchain installs itself; CI has already built the checkout, so it does not rebuild.
- A child is awaited to exit before its folder is removed, or it keeps writing into it.
- Real Daemon replies get a long wait so a slow runner never decides a test.
- No variable of the user's live roundup reaches a test Daemon.
- A Daemon that exits at once closes its input; the wait that follows reports the exit.
- Browser tests reuse the shared App server, keep the Daemon relay private per Project, and give each server its own cache.
- Relay-only tests skip the App's transform, reporting and style plugins.
- The shipped instruction file in the Config folder is not user data, so data snapshots leave that folder out.
- Delayed signals stand for a Daemon still finishing writes, so a fixture that removes data too early fails.
- A Daemon whose socket path lies under a file exits before serving.
- The relay's socket path mirrors the Rust client's, drops non-JSON lines as it does, and opens one connection per request so calls never wait on each other.
- Terminal output takes its own socket, so backpressure cannot stall an RPC; a generator reads only when downstream asks, and a broken pipeline fails the reader rather than ending cleanly.
- A relay gap needs a fresh selection, and the offset says what was skipped.
- The relay accepts only loopback JSON posts, which another origin cannot send without a preflight.
- The relay never reaps idle connections, because a POST written onto a closing keep-alive socket is reset and not retried.
- The served App has no native window, so window calls do nothing and native choosers answer nothing.
- A fixture Agent is spawned with its question as first prompt, because a spawn without a prompt types nothing.
- The test's one-shot fixtures for roundup's own calls load after the test's own.
- The Launcher strips the API address from a child and lean children read no user settings, so only a program in front of Claude can route them and the Project settings must pin the permission mode.
- A model slot older than ten minutes belongs to a dead run.
- A test records the file write an Agent made, because an Agent owns only what recorded writes touched.
- The fake prompt loop needs a log setting even when the log is unused.
- Landing needs a clean Base, so the Project copy is restored after checks that dirty it.
- A Message is the same delivery as typing into the Door's Terminal.
- The Daemon reads a Stop that asks the user as needs-you, shown like a native one.
- Only a real Daemon proves that its Pad events and list carry a need into For you.

### Fake Daemon

- The App's own polls never consume an injected failure.
- The Shelf shows what a running Agent owns, so seeded Todos and Pads belong to running ones.
- A real Daemon sends events and answers moves in later tasks, so the fake does too.
- The fake gives each changed Pad text a new Revision, as the Daemon does.

### App behaviour tests

- The first harness load compiles the bundle, so it happens outside any test's time budget.
- A refused save emits no acknowledgement, so a test waits before proving no rename started.
- A Todo body saves as typed, so the Daemon can refuse the first save.
- Keys are observed before the shortcut registry consumes them, and the first frame is sampled inside the page rather than given a retry.
- Native Enter and Space clicks are seen by a listener installed before the key.
- Key closes are instant or use the key duration, so only focus is checked at the next frame and the layout settles later.
- A row is selected itself, because its centre can hold a hover action.
- Dense harness tests dispose siblings together and query by identity to stay within the test time rule.
- The harness test stubs the rich editor, which has its own test, and checks only the seed-to-Drawer wiring.
- A save-suppression test waits just past the autosave debounce.
- A Pad list row carries no text, so the open and each changed Revision are each one read.
- Pointer input waits for the lazy editor and the finite transitions, not for scroll-driven animations.
- The keyboard reaches the Todo tick box so the native change event is real.
- Many Todos are seeded while the tab is closed, to avoid a layout per create.
- A drop's target and calls do not depend on the scheme.
- Shelf focus moves synchronously within each key, and tabbing also leaves the Shelf so a window cycle cannot hide a wrong order.
- A reopen follows the landed saves, as a person's does.
- A field's opening and focus effects are flushed before a keystroke, as a browser would.
- A text editor is kept only for a font draft restored before the App is built.
- Some rename holders close on blur.
- The native capture panel is a second production entry point, and its port delivers only after the panel subscribes.
- The narrowest supported window is 1280 by 800.
- Browser runs use an empty browser config, batch commands to avoid reconnecting, and leave stubborn temporary profiles to the OS.
- The Door starts once the Rail tree acknowledges its Workstream, and a cancelled chooser creates no asynchronous work.
- The first-run boundary test runs by keyboard only, because it checks the served seam and not an input path.
- After resume or restart a test waits for the new Attempt and Terminal, so a stale idle status cannot pass.
- A Daemon restart needs a fresh page, and the reopened App restores the selected child without a closed fold holding it.
- The terminal size program is reused from the Daemon's spawn scenario rather than writing another simulation.
- A resize redraw clears the screen, so the first frame is read from the output log.
- A Todo follows its creator, so it is created with the Door's identity.
- The harness and production pages share one sheet list, so a sheet imported beside it reaches only one; dev ids are paths matched by tail, and a Token override of a vendor value is judged as the App's.
- Socket backpressure is respected: a completed write is the send barrier, a pending one proves the dedicated connection holds, and a reply barrier proves control still works without timing.
- The accessibility tests keep jsdom's own null canvas context, because a working one lets colour be measured.
- Without layout the accessibility engine answers colour as incomplete, which the tests keep from counting as a pass.
- Rail rows load after the region mounts, so the accessibility run waits for them.
- Every selectable Terminal is shown once first, so a later selection is a return.
- A scroll host that also positions itself relative is the override the library sheet once needed.
- Scroll boxes that list no Daemon-pushed rows need no scroll anchoring.
- One test-only browser file holds an image tag only inside markdown fed to the sanitiser.

### Tokens and styles

- The diff follows the App theme through color-scheme; a note under its lines reads diff values and the notes bar reads App values.
- A leading mark is measured over one full wash, the bar then the diff ground.
- Floating surfaces have one stacking order.
- Disabled neutral tones sit between two grey steps and keep 4.5 to 1 contrast.
- Row text inset is title geometry including empty leading slots, not a space step.
- Zero lengths stay typed so they remain valid inside max, gradients and fallbacks.
- Pads use one modular type scale, independent of interface and Todo roles, with the first heading on whole pixels.
- Native buttons and shadow-root controls dim their pressed ink.
- Explicit Mode choices use the same Token columns whatever the host scheme, and set color-scheme so vendor values follow.
- Fira Code ships upright faces only, so italics are synthesised.
- The toast stack and edge are flat, unlike ui-sdk's card and handle shadows.
- Local grounds resolve on the scene container so they do not inherit a root-resolved mix.
- Inside the Rail and Shelf the sunken ground follows the region ground.
- Vendor defaults have no owned duration; App reduced-motion durations are generated from the duration Tokens by the build.
- Floating labels and disabled controls keep a distinct dark fill, and root aliases avoid a local self-reference.
- The focus rule paints above opaque Terminal pixels, and Shelf tabs keep their own owner though the shared bar hosts them.
- The Drawer scrolls, so its own outline rather than a child stays on the panel edges.
- Region paint stays below portalled tooltips without moving resize anchors, and nested resize edges anchor to the columns, not the clipped Rail.

### App copy and recovery

- Reopen asks for a new Daemon for the same Project and is off while one starts.
- The digest used to hash a Project path is never shown.
