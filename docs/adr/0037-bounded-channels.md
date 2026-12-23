# Bounded channels and their drop policies

Status: Accepted

## Decision

An owner never waits on a full channel (ERN11665c). Each `mpsc::unbounded_channel` becomes `mpsc::channel(N)`; the owner sends with `try_send`, adds one to a drop counter on `Full`, and never `.await`s a send. `clippy.toml` bans `unbounded_channel`; a file not yet converted carries `#![allow(clippy::disallowed_methods)]`, and the allow list shrinks with each PR until no file carries it.

A consumer that must see every item (a log write, a reply) is not made lossy: its channel closes the slow peer, as a slow Event subscriber falls back to the log.

### Channels

| Channel | Carries | N | Full channel |
|---|---|---|---|
| `crates/rupd/src/drain.rs`, `nudge::nudge` | a wake: the spool folder changed | 1 | drops the newest; a wake is already pending and the receiver reads the whole queue |
| `crates/rupd/src/config.rs`, `nudge::nudge` | a wake: the config folder changed | 1 | drops the newest; a wake is already pending and the receiver reloads both files |
