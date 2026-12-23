# Why the App shell and surfaces order, bound and guard as they do

Status: Accepted

## Decision

Each line is a choice in `apps/desktop` that the code cannot explain by itself.

### Release size

- The build's module list strips the checkout prefix and keys the graph by emitted file names, because its own bytes count toward the size cap.
- The startup budget reads emitted bytes and the bundler's graph, never compiled JavaScript.
- The startup budget validates every graph record, dynamic-only chunks included, so incomplete metadata cannot pass.
- Solid's runtime is one shared chunk to cut per-chunk gzip and import overhead against the startup cap.
- WebAssembly ships gzipped to keep the desktop build under its size cap.
- Only the woff2 copies of KaTeX fonts ship, because every webview reads them and the other formats add about 800 KB.

### Copy checks

- The lexicon does not know negated verbs such as isn't, so one counts as the sentence's verb, and so does a leading No.
- Copy keys must be proven by the compiler; a broad string or any is never a key inventory.

### App build configuration

- Development keeps one copy of the ui-sdk core, shared by the App and its Solid bindings.
- Radix Colors dark selectors are rescoped to the system setting, because the App never toggles dark classes and its own light class styles muted text.
- Inlined copies of the tokens stylesheet carry no Fork colour sets, and the copy a script reads for terminal type carries only type tokens.
- Imported editors keep their selection paint but cannot add rings or press washes.
- The dev server port is strict, so a busy port fails instead of opening a blank window.
- The ligatures addon resolves to its UMD bundle, because its ESM bundle imports a Node module a browser build cannot resolve.

### Web tests

- Files that start Chromium or a real Daemon run one at a time in their own project, because beside them other tests' hooks time out.
- The main-thread responsiveness test runs with the heavy files, because other browser files beside it make it fail.
- The Phone page runs in WebKit, which only the first shard installs.
- The harness route test builds for production and imports the App cold, so beside other files on a slow runner it outlasts the time limit.
- Projects in one group share the worker pool and a later group waits, so no App file overlaps a heavy one.
- The test timeout is 15 seconds because real Claude and Chromium files starve a file's first test; the owner chose it.
- A flaky test is retried once and listed as flaky, and no web test asserts a product time bound on a real clock.
- Vitest returns empty CSS by default, and some tests need the real rules.
- jsdom resolves the server build of Solid unless told to use the browser one, so packages importing Solid run inline and share one runtime.
- Test servers turn off Solid's performance tracks, which about doubled the longest block the responsiveness test reads.
- The startup capture uses only the deterministic terminal observer, never the logged-in Claude ones.
- A missing browser skips a browser test only off CI.
- Module spies are used where ES exports cannot be replaced.
- A frame clock is faked before the app loads, because motion captures it at import.
- Fake timers hold the microtask that publishes a write, so tests flush.
- A hidden announcer keeps the last words, so queries must skip it or expect them.
- The tooltip library keeps a tooltip open while the pointer moves toward it, so a leave event carries a position.
- An animated SVG child relays out its page each frame, while the outer box turns on the compositor.
- Capture tests record pictures for the critic and assert no layout.
- A touch tap on iOS sends on touch end, because a prevented touch start cancels the click.

### Native shell startup and diagnostics

- Only the native entry point shows dialogs, so mock runtimes never open one.
- A build that must open nothing says why before any Daemon starts.
- Daemons answer on their own time, so the event loop never waits for them.
- The Dock icon is rendered off the main thread so the window's ready state never waits for it.
- The main function prints no error, because every failure is already reported and the boxed error would disclose plugin content.
- Errors in window setup become panics inside the event loop, so they are reported before unwinding, without the foreign payload.
- The host's panic hook is restored outside unwinding before the fatal failure continues.
- Shell diagnostics log no user content; only the App's own causes and typed foreign causes are written.
- The shell is no Daemon: a failed start is read on standard error.

### Alerts

- The App raises an alert only when the webview asks.
- An alert holds the permission lock while it waits, so a second alert shares the answer, and a timeout is not remembered.
- A denial set in System Settings is read separately from the permission answer.
- A development build has no bundle, so it has no notification center to ask and must send banners as Finder, or the library opens a dialog.

### Channels and versions

- Tauri names the bundle and the App file from the product name.
- The version check reads the same feed the herdr-core update reads, so a version found is one the update installs.
- herdr-core's update never runs unless the caller asks.
- Version bounds cover the path lookup and the wait, so a silent program cannot hold a read open.
- Release feeds are read with the platform's curl so the user's proxies and certificates apply; curl exits 22 on an HTTP error.
- The installed herdr-core version is read again on every look, so one just installed shows.
- The first look waits briefly for the webview to say whether looking for updates is off.

### App updates

- Nothing installs or relaunches until the user presses the update button, and that press installs what the feed offers then.
- Installing leaves every Daemon running so Agents keep working.
- The dev release keeps only its newest build, and the updater reports a missing build only in its error text.
- A failed update's text starts with a kind word the webview reads to pick its sentence; the feed's text stays out.
- The updater reads a feed's error answer as no release.

### Feedback and facts

- The App captures no screen, so macOS never asks for Screen Recording.
- A feedback report never carries an environment value.
- The reported version is the bundle's, not the workspace crate's.
- Only the exit status of the GitHub sign-in check is read.

### Forks

- Finder gives a launched App no environment, so the Fork's launcher names its folder and drops the live App's variables.

### Performance measurement

- No method accepts code or a destination path for the idle measurement.
- Only shutdown of the idle measurement has a deadline, so no timer wakes the measured workload.

### Links

- Native link delivery waits for the main webview, and addresses stay opaque until they are read.
- The single-instance plugin forwards links on Linux and Windows, while on macOS only the deep-link plugin consumes opened addresses.
- The App subscribes before deep links initialize, so a cold launch and later deliveries share one route with no replayable snapshot.
- Opening an address runs off the event loop, because macOS launch services can block.
- The editor lookup returns no answer on failure, so a failure never reads as an answer.
- A file is text when its first bytes hold no NUL and are UTF-8, the test Git and ripgrep use.

### Menus and menu bar

- Only the two history commands are replaced, leaving native Cut, Copy and Paste responders intact.
- A plain key belongs to its control and shows as a hint, never as a global accelerator.
- A choice event arrives just after the popup menu returns.
- The menu item constructor is the platform boundary where tests inspect the arguments given to Tauri.
- State symbols differ in shape so state reads without colour.
- AppKit closes a menu its owner replaces, so a new presentation waits while the list is open and only the newest is kept.
- The menu is restyled at each opening so ages and light or dark tones stay current.
- The Dock and other platforms draw only a plain title, so it carries both lines.
- The mark is 36 pixels for the 18 point menu bar at double scale.
- The mark is alpha only, so macOS supplies the ink for the current appearance.
- The held presentation is released after the close returns to the event loop, so a chosen action reaches the list it came from.
- AppKit and Muda require the main thread, and no native pointer leaves it.
- A Dock row keeps its original identity while tracked, so a removed Agent is reported instead of another being chosen.

### Files and windows

- The pasted image limit is about five 4K screenshots and below a clipboard holding video frames.
- Pasted images are kept seven days, far past any Agent turn that reads them.
- An oversized dropped file is refused before it is read into memory.
- The data store is reached only from Rust.
- The data folder is set once, so a test's folder is never replaced by the user's.
- A name change compares its captured base under the write lock, so a stale editor cannot replace a newer name.
- Window operations use the invoking native window, never a label the webview picks.
- Resetting a browser location acts on the invoking webview, not the plugin's stored settings.
- Cargo reruns on every build for a missing watched path, so each watched git path exists.
- A transparent window needs both the native and webview settings; an overlay title bar alone stays opaque.

### Native tests

- AppKit work must run on the main thread, which test worker threads are not, so those tests have their own entry point.
- Tauri runs the setup hook only when the event loop starts.
- Capture panel tests use the real system shortcut registry, not a stand-in.
- The native message dispatch is observed before dismissal can exit the process.
- The check recipe builds the Daemon once, and no test builds it.
- A test keeps its data folder rather than delete it under a Daemon that has not exited.
- The shipped Config instructions are not counted as App data.
- Recovery tests keep a task runnable so paused Tokio time cannot advance on its own.
- A folder of old Agent definitions is data the Daemon refuses, which tests use to force a failed open.
- The open-Project test waits long enough that a leftover retry would already have started a Daemon.
- The restored window is clamped by the system and applied asynchronously, so geometry is asserted after reveal and expected bounds are read before fullscreen changes the work area.
- The window is not discoverable until Tauri reports ready, after the restore event.
- The test runner's display and title bar may limit the restored size.
- Tao queues resize and move separately, so width can settle before position.
- The fullscreen exit animation moves the frame after its size settles.
- AppKit's enter and exit notifications separate fullscreen transitions.
- Comparing icon colours skips faint edge pixels, which are too transparent to see.
- The partial-write test limits file size in a child process only, giving a real partial write.
- Closing the trace pipe lets strace detach and resume the stopped writer before it is killed.
- The readback failure test skips the opening read, so the injected error hits only the readback.
- The dev recipe test kills its process group, because without the guard the recipe may open a window.
- Fake programs on a private path use shell built-ins only.
- A test cannot sign a package, so the signature check is what stops the install.
- Fake Daemon fixtures pad their folder to an exact socket length instead of assuming the temporary directory is short, so a long one fails loudly.
- Opening the release fifo blocks until the fake reads it, so a fake that died first would hang the test.
- On Linux, Tauri creates webview data folders in the real App data folder, so tests point every App folder at the fixture.
- The restart test changes only the child Daemon's PATH and Claude configuration, never the test process's or the user's.
- A reftable repository cannot be opened by libgit2, so it still reads through git and keeps the App's time bound.
- The Spare Worktree is off where the call under test must add its own Worktree through the wrapper.
- The update-exit tests leave the herdr-core session running after the Daemon goes, which a quit does not.

### Clipboard

- Editor copy keeps the webview's own selection and undo behaviour; only App-authored writes go to the native pasteboard.
- A paste event is read while its data is still available.
- Permission-refusal advice has no producer, so a clipboard failure shows the real platform cause and a recovery the user can take.

### Commands and Daemon calls

- A command may start inside a component body, so its state takes writes from an owned scope.
- A keyed change reads first and never drops that read, because a lost acknowledgement may already have applied it.
- A read with nothing to ask returns at once, so a first call reaches the Daemon in the same tick.
- A refused change is reported with no extra await, so the caller resumes in the same turn as a plain failure read.
- A failed contract ping says nothing at connect, because every later call fails and says why.

### Events and links

- Only the latest resources-changed Event of each Agent is kept for replay.
- The native guard refuses any navigation the App's link router misses.

### Appearance and motion

- Increased contrast redefines only lines and grey, never an accent Token.
- The working arc turns the whole svg element, because an HTML box turns on the compositor and an SVG child repaints and relays out its page every frame.
- The glyph's computed style is read before Solid redraws it and before a running fade is cancelled, so an interrupted fade or turn continues from what is on screen.
- Glyph styles are read only when a crossfade runs, because a read in every mounted glyph forces a style recalculation per row.
- Stacked opaque glyph marks fade on a paired curve, so the combined glyph does not dim at the midpoint.
- The crossfade memo passes only a changed Kind, so a redraw with the same Kind starts no fade.

### Ask bar

- A newly typed longer name is a new choice of recipient; a replacement that matches unchanged text is not.
- A draft is read back only after the writes that chose it have settled.
- The pane a part opens into must be mounted before it takes focus.
- The caret goes in after the field and the draft have settled.
- Deliverable metadata stays apart from resolution, so no resolved path survives between opens.
- Matching publication ids keep their row and keyboard focus across snapshots.
- A requested list mounts on first request and then only hides, so it keeps its selection.
- A request made from a Terminal brings the Overview forward first, as the Project menu does.
- The tool call line follows the AffectUI Tool Call Card, under the App's Tokens.
- The floating Ask panel needs a hairline and elevation, or it reads as cut into the list below.
- The full-row opener keeps links out of its accessibility subtree.
- Native link focus scrolls a clipped cell, so the ellipsis is dropped while a link inside has focus.

### Drawer

- Moving focus on open costs about 16 ms and dirties the window, so it waits for the frame after the content's first layout.
- A Terminal covered by a Todo or Pad is hidden and never unmounted, so its program keeps running and no resize is sent.
- The centre takes the Drawer's width once, when the slide ends, because a width never interpolates.
- Turning reduced motion off replays no slide.
- The settled layout is flushed before the Shelf's own transition policy is restored.
- Only the visible border dismisses; a missed press in the padding keeps the work open.

### Project strip

- A tab the list cuts fades across the piece that shows, so no half box stands at the end and the user sees the list goes on.
- The open tab is never faded, because a list barely wider than one tab would hide the only tab in view.
- The cover uses fractional layout, so it leaves no sliver of the cut tab and never reaches the next one.
- An edge marker resizes the list only when its cap really changes, so measuring cannot chase its own layout.
- A marker that appears narrows the list, so the next two measures bring the open tab back into view, a few times at most.
- Scroll offsets round to whole pixels and layout does not, so a revealed tab's start never ends short of the list.
- The open tab is revealed once the strip has a width, so a tab opened before first layout is not left out of view.
- The close question stays the same object until its Project or running work changes, so an unrelated update never asks again.
- The close button is outside the accessibility tree, so focus returns to its tab.
- A tab stays the same element while its name, mark or counts change, so focus and hover survive.
- A click on another tab can leave focus on the page body, so arrow keys then move from the open tab.
- A tab name keeps its last characters when clipped, so similar names stay distinct.
- The rename editor stays until the destination tab receives its click, so tab geometry does not move under the pointer.
- Native title writes run one at a time, so an older write cannot land after a newer title.
- Title space is split evenly, so the title's midpoint stays on the whole window.

### Feedback

- The log is cut first when the browser URL is too long.
- The gh check runs while facts are read, so the dialog opens knowing what it can send.
- A send with an unknown outcome leaves Send disabled, so no second submit files a duplicate.

### Fork sheet

- Channel names and colours mirror the Channel list in the contracts crate.

### Inbox

- The Inbox keeps its last rows through a failed read.
- Unread comments are read before the Overview chooses its first section.
- Escape on the Inbox is taken while a row owns selection or disclosure, so the Drawer does not close under it.
- The empty unread count stays in the page for a screen reader without holding a blank line.

### Failures and messages

- A failure belongs to the stretch its item is present, so an item that leaves and returns starts clean.
- A dialog shows its own form failure, because the Toast region sits under the dialog's backdrop.
- A message keeps the Project name it had when it appeared, so a card does not change when the user switches Project.
- A toast's card wraps its message whole, so no title repeats it.
- A message with details keeps the full width, so opening details reflows nothing.

### Shelf rows and icons

- The entry row scrolls into view again when the list above it grows.
- Inline icons centre on the font's x-height and slot icons on the first line, without moving the vector.
- A row title sits above the row's full-size click area, so its tooltip receives the pointer.
- The xterm link canvas stays below the empty message and its actions.
- The Lucide glyph named letter-text ships only as the text-initial module.

### Extensions

- Statechart labels are measured after their fonts load, so no label leaves its box.
- The last chart height is kept, so switching Todos or a first layout does not shrink the area.

### Lazy loading

- A chunk fetched on idle mounts on first open with no loading frame.

### Test platform quirks

- ui-sdk keeps hidden tooltip text, empty alert announcers and an empty toast list in the page, so test queries must exclude them.
- jsdom has no layout, hit testing, layout-shift observer or token reference resolution, so tests supply each at its boundary.
- Fake only the discovery deadlines; faking setInterval strands jsdom's shared animation-frame clock after restore.
- Writes through the storage queue land before storage is cleared, or the next test starts on the previous state.
- A pointer press focuses a Rail row before the click lands, and that move would cancel the Pane's focus claim.
- The browser has no native host menu, so tests deliver menu actions through the host event seam.
- macOS sends contextmenu on press and then pointerup; Linux Chromium orders it later.
- Recording the screen replaces the browser context, including its media emulation.
- A new browser and profile is needed for each contrast mode.
- Flush strip measurements by hand, because a headless page holds scroll and resize frames.
- Layout uses one sixty-fourth of a pixel, and transformed edges keep floats.
- Solid reads lag writes until the microtask flush, so two clicks in one task would undo each other.
- One browser connection serves a sequence of key steps, to keep the run short.
- Four browser slots run four cases in one wave where three took two.
- Milkdown owns Tab inside its editor, so focus sweeps run from both ends.
- A Toast lasts 10 s, so a long case rests the pointer on the stack, again after each window blur.
- Animations are paused so a preference change interrupts a slide instead of command start-up consuming it.
- A reversal is driven inside one browser task, so command round trips cannot turn it into two settled slides.
- Screencast frames are recorded by a Node process, because jsdom cannot receive Node WebSocket events.
- A second screenshot loop can miss an entire half crossing, so the existing screencast is recorded once.
- Quarter speed uses the animation playback rate, never a longer Token.

### Order of steps

- The Ask placement request is read before submit, because submitting makes the draft pending and empties the field.
- The Fork branch field is drawn before it is selected.
- A cancelled tick-box click settles before the retained choice is clicked again.
- A rename field keeps pointer drags for text selection, so the tab is not sortable while renaming.
- The tab menu shows the tab as it is when the press is released.

### More test platform quirks

- A key press made before the App registers its keys is lost, so tests repeat it until the Ask answers.
- ui-sdk keeps a tooltip open while the pointer leaves toward it, so a leave in tests must point away.
- jsdom has no layout and Ark drops zero-size controls from focus targets, so tests give elements a size.
- Tooltip tests wait past Ark's 400 ms open delay.
- Lazy content is loaded before a reversal is measured.
- The full-viewport Drawer fixture needs a window resize after the width floor changes, so layout measures again.

### Links header

- A status with no revision yet is told apart from the next one by the time it began.
- A header ref runs before its element is attached, so the pane or header around it is read later.
- The app sends no folder path when opening an Agent's folder; the Daemon names it.
- json-render has no Solid 2 release, so the app patches its build until upstream supports it (owner, 2026-11-17).
- The links catalogue carries no descriptions because no model reads it.
- A made icon stands a step apart from the links, so the Agent's links and its work read apart without a label.
- The links popover sits beside the header on one row, never over the header's icons or over Terminal text.
- A header tooltip stays within five words.

### Project map

- Starting an Agent is the only place the map spends model usage.
- The map loads when idle, outside the startup bundle.
- The same folded folder is always the same object, so its tile keeps its element when a level is sized again.
- A level whose every tile is small stays whole, so opening the group of smaller items never shows itself again.
- The map re-sizes tile grounds rather than scaling them, so text is never scaled.

### Generated text

- Markdown uses marked because the editor's parser stops at a syntax tree and turning it into safe HTML needs dependencies the app does not have.
- HTML an Agent wrote is shown as text, never as markup.
- Images in generated text are not drawn; their alt text shows.
- A table ends at the first line without a leading pipe, because Agents write their next step directly under the rows.
- A fold holding a second fold stays text, as in a Pad.

### Panel widths

- A Project switch changes no panel width, and a saved change does not reset widths the user is dragging.
- A save takes the values the caller just wrote, because a signal reads the old value until its update lands.
- The Terminal is not refitted while an edge is held, so a drag sends one resize at most.
- Saved widths are per machine window, so a browser test clears them for the next one.
- The Terminal measures and loads its font before the first fit, so a resize test waits for that fit before counting drag refits.
- Live output redraws the Terminal during a drag, and that redraw must obey the same refit guard.

### Resources strip

- The strip reads again only when an event says an Agent's numbers moved, never on a timer.
- Selected-Agent numbers hold their height when empty, so the Terminal never moves.

### Settings

- The appearance control shows the clicked value until its save settles, because the app changes only on commit.
- Each setting has one control, mounted by a page or by a search result and never both.
- A closed Settings view keeps the last model list and asks again each time it opens.
- Keys are read from the action table, not the live list, because registering a row would rerun the list for ever.
- A dialog, menu or list kept in the top layer lets its Escape bubble through Settings, and that Escape belongs to the layer.
- The terminal preview rebuilds its sample after fitting, because without scrollback a resize can drop rows.
- The preview reset is queued with its text, so an earlier write cannot append after it.
- The preview repaints a frame later, after the app's appearance change has updated the colours it reads.
- Focusing a linked control waits for deferred controls to mount and runs after the view takes focus itself.
- A setting equal to its default is not stored, so a later default reaches the user.
- Each stored preference falls back to its default on its own when unreadable.
- A failed durable write changes nothing.
- A saved Door resumes its own engine and model; only its permission default changes.
- A saved model belongs to its saved engine, so starting another engine does not carry it.
- The native menu handler can change after a Project connects, so it is read when invoked.
- A theme follows the mode alone, so another setting changing repaints nothing.
- Alerts default to everything on for needs-you, sound only for error and alert only for done.
- Only a fixed set of chords is left to the app while a Terminal is focused.

### Switcher

- How the Switcher closes decides where focus goes, and an action that took no focus leaves it alone because its reply may still take it.
- The dialog library treats none as no focus move, while returning null falls back to the trigger.
- The chosen pane mounts before the dialog asks where focus goes.
- Text matches are asked only for a typed query, not for one restored on opening.
- An invalidated captured action never turns its query into a create request.
- The modal layer is released before an action runs, so the action does not see a modal open.
- The focus trap can hold focus until the selecting batch ends, so only the requested destination keeps it.
- A recovery action runs before blur retries storage and removes its button.
- Focus returns to the query after the pressed button is removed.
- The text field gives no select event when restoring, so the saved caret is set on focus.
- The picker closes before the Project switch asks for focus, because focus is only requested with no modal open.
- The Switcher handles move and choose keys itself when a click left focus outside its field.
- Recording a key is its own modal layer, so no other chord runs and nothing reaches a Terminal.
- Moving focus out of an open Switcher dismisses it.

### Toasts

- The notice line is one reserved line, so no card floats over content unasked.
- The toast library owns the only live region, so a card is never announced twice.
- The queue keeps its list outside a signal, because it plans from the list before a signal would commit it.
- Cards render under the queue's owner, because an effect's notice has none.
- The summary card counts in place, because showing it again would restart its time.
- Closing cards stay findable until the next push, for the click that closed them.
- Waiting toasts are polled only while some wait, so an idle app runs no timer.
- Messages of work the user did not start show nothing and go to the log.
- Any later undoable action takes the undo toast down, so its Undo always names what history would undo.
- A Project set below everything raises no sound for a Todo edit.
- The chime creates its audio object on first use, so an idle app holds none.
- A sound that cannot play is ignored because the toast still shows.
- An update is announced once per version across checks and launches.
- A failure toast lasts longer than a notice so Retry can be reached.

### Sharing

- Accept and Deny in the knock sheet are the only senders of an answer.
- The guest reads four words aloud so the owner can compare them.

### Window and native requests

- The window measures outside the task that applies a closing hold, to avoid forcing layout inside it.
- A rebuilt placement object must not restart a slide that already ran.
- The centre takes its final width once when a slide ends, never by interpolating.
- A changes fold widens the centre at its start, so no refit waits for the slide to end.
- The Tabs panel contains the Project regions and only the selected Project is rendered.
- A drag hold opens a row or tab after a wait above a passing drag and below one that reads as stuck.
- Only the foremost painted element takes a drop, so covers never expose rows behind them.
- A tab drop is delivered after the selection renders, and reports its own position when nothing can take it.
- Selecting another destination would drop a newer input even without moving focus.
- The native open and place modules load late to keep the startup bundle unchanged.
- Only the Daemon parses and authorizes a link, and unopened Projects are never discovered by folder names.
- The surface's own Project answers a link first, and only the link's own Project names a failure.
- A menu bar row whose Agent or Terminal is gone drops silently, and native shell refusals only reach the log.
- The menu bar reads the real clock, not the app display clock, to avoid adding reads to the idle budget.
- Each queued request gets its own buttons, so one press cannot decide the next, and focus stays on the same choice.
- A failed open replaces the consent dialog before focus returns, so the connected background target is kept.
- Editors never mount while saved work is unavailable.

### App process

- The senders of the Projects' tasks are the one list of open Projects; a task that ended is left out of every read.
- A launch sends every Project's open before it awaits any, to keep cold start short.
- A Project whose Daemon fails to start at launch stays listed as not running.
- An update ends each Daemon without closing its stdin, so no Agent is stopped, and only after every Daemon answered `rail.tree`, which shows its records are saved.
- A Daemon's stdin is never written: its closing tells the Daemon the App is gone.
- The start secret stays in memory, so the type holding it has no `Debug`.
- A grandchild can hold the Daemon's stderr open, so the drain of it is bounded.
- A start failure leads with the Daemon's last stderr line, since the App shows only the first line.
- The bound notice only permits a connection; a `daemon.ping` proves the Daemon ready.
- The App removes its socket file, so a crashed Daemon's leftover never fails the next bind.
- An installed build's Daemon gets no checkout variables, and Dev's keeps its own herdr-core session.
- Terminal bytes cross to the webview as raw bodies, never JSON or base64.
- `link_read` runs as an Extension Actor, which has no Reach on the Project.
