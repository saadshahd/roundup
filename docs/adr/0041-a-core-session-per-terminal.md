# Each new Terminal gets a herdr-core session of its own

Status: Accepted. Amends ADR 0018, which put every Terminal in the session `roundup`.

## Decision

The Daemon starts each new Terminal on this Mac in a herdr-core session it makes for it and ends with it. The session is part of the Terminal's core address, `<session>/<id>`. An address with no session means the shared session `roundup`, which now only holds Terminals an earlier version started and answers `machine.list`. ADR 0018's environment rules hold for every session.

## Considered

- **One session for all, as before.** One queue serves every Terminal in it, so a flood in one delays the keys of all.
- **Two connections to one session.** The queue is in the core, not in the connection.
- **A session per Agent, or a few shared by many.** Two Terminals of one session still wait for each other.
- **A separate record of which Terminal is in which session.** A second thing to keep true beside the address, and every place that compares addresses would need both.
- **Sessions made ahead of need.** Making one took about 23 ms on Linux and 80 ms on the Mac that made 60 at once. Not worth idle processes.
- **A change in herdr-core.** Not ours to make.

## Why

A key's echo must not wait for another Terminal's output, and a session is the only part of herdr-core that has a queue and processes of its own.

## Consequences

- Each Terminal costs one more server and one more holder: 30 Terminals took 109 MB in 90 processes against 79 MB in 3 (Linux, herdr-core 0.1.23).
- A Terminal that floods still uses as much processor time as before.
- `HC_SESSION=roundup hc ls` no longer shows new Terminals; `~/.local/state/herdr-core` holds one folder per Terminal.
- A version of roundup from before this record cannot find Terminals in their own sessions and reports them as lost; their programs go on.
- `herdr-core update` restarts one session. The others go on with the version they started with until `Restart core` or the Terminal's end.
- A session that hangs stops the starts of the Agent it holds, as a hung shared core did for every Agent, and of no other. After the Daemon restarts, a hung session that no owner record names (a user's shell) could hold any Agent, so every Agent start waits up to 15 s and fails until that session answers or its core is ended. A second program for one Agent is worse than a refused start.
- After an upgrade the shared session's core stays until it is stopped or the Mac restarts.

## Notes

Scenario: `scenarios/terminal-sessions.md`. The name is 7 characters because the core puts it twice in a socket path (HOME, 47 bytes and twice the name, measured), and `roundup` is that long, so no HOME that works today stops working. The Daemon ends a session with `server.stop` and then removes its folder, which the core leaves behind.
