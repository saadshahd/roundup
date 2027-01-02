# Why `rup`, the native layer, the Pads and Project stores and the RPC client guard as they do

Status: Accepted

## Decision

Each line is a choice in `crates/rup`, `native`, `pads`, `storage`, `rpc` or `perf` that the code cannot explain by itself.

### `rup`

- `rup mcp` bounds a Todo or Pad call at `CALL_TIMEOUT`, because past a few SQLite statements the Daemon is wedged and a hung tool call would hang the Agent's turn.
- The `tools/list` reply carries the `ttlMs` and `cacheScope` the client's schema requires, and is `public` for an hour because the tool set is fixed for the life of the process. rmcp strips both for clients older than 2026-07-28 and offers no option to keep them, so `CacheHinted` adds them after its handler answers.
- A deletion with no caller's retry key gets one made in the shim, so a replay after an unknown reply is possible; the Daemon makes none.
- A tool left out of a Door's list needs no other guard: a call to it is an unknown tool and reaches no Daemon.
- A silent Daemon fails that call alone and the shim stays up for the next one.
- After a tool error from a closed pipe the shim exits the process, because returning would block runtime shutdown on the pending stdin read.
- The shim negotiates the SDK's supported 2025 revision rather than advertising a newer one it does not implement.
- A machine cannot ask whether its Agent is a Door, so the Door's `agent_digest` stays on the machine's list and the Channel report waits for the Mac.
- `rup signal` and `rup context` exit only 1 on bad usage, never 2, because exit 2 would tell Claude Code to block its tool call or prompt.
- `rup context` gives up on the Daemon inside the 5 s Claude Code gives a hook, and exits 0 on failure so the Agent still starts.
- A hook never waits for the Daemon, which may be slow, away or mid-update: `rup signal` appends to the Spool and the Daemon drains it.
- `rup` runs on one thread, and `crates/rup/tests/signal.rs` fails if tokio starts a second.
- Numbering and queueing a report happen under one lock, because the Daemon's Mark drops a report numbered below one it already applied.
- A sequence number is fsynced before it is used, so a crash skips a number and never repeats one.
- A Spool item is shown to the Daemon before it is fsynced, since an fsync on a busy disk outlasts a prompt Status; `rup signal` still exits only after it.
- A named pipe rings the Daemon, since a hook never connects to it (A8473a), a file watch can be refused by the OS, and a pipe has no path limit; the Daemon keeps a write end open so the pipe never reads as closed.
- The live socket connects as `you` and the Daemon refuses any other user claim, so a user with another id is refused before a call.
- `rup share-pipe` only half-closes the socket when the peer closes, so the Daemon's last bytes still arrive.
- The `rup ci setup` template is filled in one pass, so a value holding a marker is never substituted again.
- Secret, plugin and marketplace names are restricted to plain words because they go into YAML and a shell line; a JSON string is used as the double-quoted YAML scalar, so `${{ }}`, `: ` and `#` stay inside it.
- A repeated text flag is often an argv, so its values may start with `-`.
- `api.list` and `api.describe` run without an Agent because reading what the Daemon serves touches nothing.
- An Agent's tool takes no id the shim can fill with the caller's own.
- `rup actions` and `rup do` check names only for the user, since the Daemon refuses an Agent before it reads the name.
- The `tools/list` schema in the MCP tests is copied from Claude Code's minified source (`strings` on `~/.local/share/claude/versions/<version>`, grep `"tools/list":`), so extract it again on a `claude` upgrade, or a new required field breaks `/mcp` while the tests pass.

### Native layer

- Native code owns every Objective-C object and main-thread obligation; callers pass only safe Tauri handles, and no native pointer or receiver crosses a module's interface.
- A removal alert that cannot be shown refuses the removal, as Cancel would.
- Fullscreen is observed through AppKit's completed transitions, because Tauri's `is_fullscreen` also reports the in-progress target; restoring the position waits past both notification and delegate, whose order is unspecified, and past Tao's asynchronous titlebar-style restore.
- The Capture panel is placed by the monitor's work area because Positioner 2.4 centres in the full screen bounds, and it is selected on the display before Positioner runs.
- Capture plugins are registered through builder composition, which avoids taking AppHandle's plugin lock inside another plugin's setup.
- The Dock's owner is held weakly, so a dropped adapter is inert, and each rebuild allocates a fresh native identity so a retained old target cannot act.
- The Dock menu is retained for Cocoa's +0 callback convention, so it stays alive even if the caller drops its owner during refresh.
- Errors from a native library may carry window titles, paths or user text.
- Menu hints are drawn by a zero-height accessory view, so action rows keep `view == nil` and AppKit keeps titles, keys, highlight and tracking; it also supplies the menu window without a window-update notification during native tracking.
- The hint view allows vibrancy, because a plain subview paints the same colour darker and heavier than AppKit's key equivalents, and a resting hint uses the tertiary label colour because the menu material brightens alpha-white.
- `KEY_INSET` is 15 pt, measured on the owner's Mac against the key-equivalent column, and applied to the laid-out menu width, never the longest title.
- The overlay polls for the highlight flip, because AppKit repaints a row without invalidating it and muda owns the menu delegate.
- Edit stays manually enabled, because Terminal Copy is handled by the webview's copy event even when WebKit's validator would disable it.
- Two-line rows are styled on the live `NSMenu` after Muda builds it, since Tauri's and Muda's items take plain text; a tray menu is styled before the tray holds it, because AppKit measures the rows at the first opening and would clip them.
- The menu-tracking observer is leaked on purpose: it lives as long as the process.
- `banner_permission` never waits for the owner, and an unanswered system query reads as not denied.
- AppKit's accessibility preference decides transparency even when WebKit lacks the media query, and an unavailable AppKit selects the opaque fallback.
- WebKit has no public API for drawing at the display's rate, so the private selectors are named only in `webkit_rate`, and a WebKit without them keeps its default.
- The App asks WebKit for its data directories and never infers a Library path.
- The menu harness runs on the process main thread with real WebKit and dispatches events itself, since it has no running event loop.

### Pads

- The per-Pad key of a cascading deletion comes from the caller's Rail operation and the Pad's creation, so a replay meets the same receipts; client keys live in their own half of the ledger so the two never collide.
- A cascade's file deletions are staged and restored on drop, and committed only after the Rail commits.
- A restore creates mirrors without replacing any file and keeps them only after SQLite commits.
- A rename hard-links the backup into place, which refuses an occupied path and keeps external edits and metadata.
- Removal renames files beside their originals, so rollback does not rebuild text from SQLite or lose external edits, permissions or symlinks.
- Names are unique ignoring case and Unicode normalization, because APFS treats both pairs as one file.
- Only the user's read answers a `read` need, and a need, visibility or Home change leaves the Revision and `updated_at` alone because it is no edit of the text.
- A publication captures a source in its own transaction, so the capture and the publication commit share one snapshot; a resolver looks up the recorded incarnation and never a reusable name, and an unknown source is never permission to substitute one.
- A rename removes the old path only in a way a restore can undo, also on a case-insensitive filesystem.

### Project store

- A fresh image is synced with plain `fsync`, as SQLite does, because `File::sync_all` is `F_FULLFSYNC` on macOS and costs several ms of the Daemon's cold start.
- A crashed earlier start may leave a log that would replay onto the new image, so the leftovers are removed first; a racing opener or an existing file wins the link.
- A failed seed costs only the replay, since the migrations build the same database.
- Saved Modes are converted to root Agents in code, not in a migration, which must stay additive.
- A deletion receipt is read or claimed only through a `Transaction`.
- A fresh image has 8 KiB pages, which halve publication writes without a `VACUUM` at run time, and it is saved in WAL mode, so opening it writes nothing.
- Provenance is append-only: a Touch commits in its caller's transaction, its sequence orders Todo changes against reads even when the clock stands still, and an unknown stored word is an error, never a default.

### App process

- Every open is sent before any is awaited, so a cold start waits for no Daemon and they start in the stored order.
- Terminal output reaches the webview as raw bytes, never JSON, base64 or text, with a gap as a JSON body in the same order; dropping the connection releases the selection.
- Closing a Project closes its Daemon's stdin, so an `--attached` Daemon stops its Agents and Terminals.
- Exit for an update ends no Daemon that way: each must first answer `rail.tree`, which shows its Rail and owner records are written, else nothing ends.
- A Project's name is taken after `.` and `..` are resolved, since the last part of `/a/b/..` is not its name.

### RPC client and helpers

- The pending map and the closed flag share one lock, held across each whole read-decide-write, so a request is either woken by the close or refused.
- A flood of ready output yields to the runtime, so parsing never monopolizes the App.
- Optional error data from a newer or malformed peer never erases its code and diagnostics.
- A frame's first byte is a mark no JSON line starts with, and a declared length above the cap is treated as a corrupt or hostile stream.
- Response rows are staged in a bounded prefix, so a small object reserves only its actual size.
- R16 observer runs keep the whole report in the append-only row before removing scratch output, and a ceiling miss is an observation, never retried into a pass.
- The Event Bus holds its order lock across numbering and publishing, never across a storage write, so log order is live order and replay meets the live ring with no gap.
- One thread at a time flushes kept Events, so a stalled write holds back no emit.
- A replay of retained Events is queued under the append lock, so pruning cannot remove what was accepted.
- A subscriber does not wait for numbers the log has pruned.
- A module may answer with written JSON text, which spares a `Value` tree for a large reply.
- A module that cannot tell its store's revision answers none, and the caller reads.
- A handler's declared result may be another type when the answerer's wire bytes must stay as sent.
