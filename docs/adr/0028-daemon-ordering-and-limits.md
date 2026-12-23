# Why the Daemon orders, bounds and guards as it does

Status: Accepted

## Decision

Each line is a choice in `crates/rupd` that the code cannot explain by itself.

### Order and durability

- Actor and subscription changes commit before the connection reads the next request.
- A handoff ends or restarts its caller only after the caller's reply is queued.
- The Spool of a `rupd --ci` run is applied by the Daemon, since that step's hooks only write it.
- The CI outbox pushes a saved conversation's ref before the report that names it, so no report names a conversation `origin` lacks.
- A failed CI dispatch removes its ref, because the ref tells `rupd --ci --after` that the run was dispatched.
- A CI run that resumes a step continues the ref's reports, so no report id repeats.
- A CI report's effect and its Mark commit in one transaction, so a report never applies twice or half.
- Before a Todo lease is judged, waiting CI reports apply, since each one renews its lease.
- A Door's settlement marker is written before its note, so a crash after sending finds the note by its token.
- The digest reads a turn's final text before the Rail, so a `working` child never carries the text of a turn that just ended.
- The settlement and digest passes retry a fact its Door refused, since no event follows a refusal.
- `agent.wake` reads the Event head before the Rail, so a finish between the two is replayed.
- A wake stores the digest of the finishing change first, so the waiter gets it in the Message the wake fires.
- Event replay filters retired notifications before its limit, so a page of retired rows cannot hide later Events.
- The Event log uses AUTOINCREMENT, so no number returns after its row is pruned; a panel's render id does the same.
- The Event log is WAL: a SIGKILL loses no committed row, a power cut can lose the last few.
- Program status resubscribes before it reads the mirrors, so no change after the snapshot is missed.
- The phone page holds output that arrives before the open reply names the Terminal, so the resize redraw is not lost.
- A removal removes ancestors first, because their default cascades may already remove explicit descendants.
- Stores subscribe their watchers to the Bus at `open`, so no Event before `serve` is lost.
- A release of a test gate is rechecked on each change of its folder, so one made before the watch is seen.

### Files and processes

- A Deliverable's source is resolved through directory handles with NOFOLLOW, so an in-root symlink cannot reach another maker's `.roundup` Worktree.
- A Deliverable's source is opened, not only checked by mode bits, so an ACL denial counts.
- A Deliverable's read buffer is allocated once: growing from empty copies up to 32 MiB.
- A link collision never deletes the other inode, and a failed directory flush is retried even when the entry is already as wanted.
- A fork opens a database with no `-wal` as `immutable`, so reading it creates no file in the live folder.
- A fork copies with `VACUUM INTO`, which reads one snapshot while a Daemon writes.
- A per-Mac Extension record is read at each use and changed under a lock, so no other Daemon's write is lost; an unreadable one grants nothing.
- The phone's Bonjour helper ends when its stdin closes, because `dns-sd` never reads stdin and would outlive the Daemon.
- The Bonjour record goes through the Mac's `mDNSResponder`, so no second responder fights it for port 5353.
- A reported PR or effect is checked with one GET that follows no redirect, so checking never issues the effect again.
- The memory guard parks its sampler while no Agent program runs, and an Agent's end wakes it to read what the Agent left.
- The log never holds a prompt, name or path: it names Agents and Projects by id.
- A second `action.serve` replaces the first, and only the registered connection's answer counts.
- A consent question has no deadline; losing that connection ends the wait.

### Cost

- The digest folds each event in constant time and keeps no world snapshot, cache or rebuild timer.
- A terminal start or stop awaits outside the Auto lock, so unrelated Todo edits stay free.
- An Auto pass reads the Rail only when a Door can be told.
- The Rail state pass also runs on a timer, since a stall bound or a delivery failure passes with no event.
- The Resource sampler reads only the asked Agents' process trees, never the whole process table, and skips Linux threads, which share their process's memory.
- Idle Agents cost no Resource timer: the pass parks on the event bus.
- GitHub listings send the last ETag, since a 304 does not count against the user's allowance.
- Selected Terminal output is queued per Terminal and served in turn, behind replies, so one flood starves nothing.
- The Daemon holds no action list: `action.list` and `action.run` are relayed live to the App.
- `daemon.ping` writes only the fingerprint, since the method list made each round trip parse 2.7 KB.
- A plain Agent id is resolved without reading the Rail.
- A read of the database runs on the blocking pool, so a busy database stalls neither the runtime nor another Agent's report.

### Reach and safety

- A Guest may call only what `route/guest.rs` lists, and a refused call closes the connection.
- A key or hold id is checked before it enters a git ref name, where it could name another ref.
- A note to a CI Agent rides a git ref only, never an Issue comment, workflow input or log.
- The phone server refuses a request from outside the private ranges before anything else, and keeps only hashes of session tokens.
- A phone's server certificate lasts under 825 days, the most iOS accepts.
- A request without a phone session gets a JSON or HTML body, since iOS Safari saves an empty `text/plain` reply as `document.txt`.
- A dropped phone stream keeps its view for a while, since an iPhone often drops the old stream before the new one opens.
- The phone page sends a key on `touchend`, since iOS Safari drops the click after a prevented `touchstart`.
- `page/page.css` repeats values of `apps/desktop/src/tokens.css`, which the standalone page cannot import.
- A wake request of a stopped waiter stays, since a resume of it is the same Agent.
- `route/policy.rs` is the one table of per-method behaviour; no other file compares a method name.
- Selectors are canonicalised before any authority check or effect, and only declared reference fields are read.
- A reserved sender name keeps its meaning even when an Agent shares it.
- A retained removal receipt keeps its authority and its key-conflict precedence.
- The App's relayed `link.read` is the one Extension claim a socket may make, and only after `app.attest`.
- Global preferences live beside `projects/`, never in one Project's database.
- The Daemon repeats the App's bundle identifier to find the App's data folder.
- Bundled Extensions are never looked for in a checkout, or every test Daemon under `target/` would load them.

### Tests

- The wake and idle-end tests yield instead of sleeping, because a paused clock jumps past a timer a sleep waits behind.
- The digest cost test compares back-to-back 1x and 100x batches and takes the median ratio, which cancels a loaded CI core.
- The fork tests leave `-shm` out of checksums, since any reader takes a mark in it.
- A test on one Bus uses a later subscriber's event as proof that an earlier one was consumed, because delivery is in order.
