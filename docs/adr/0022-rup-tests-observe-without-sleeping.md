# Real-Daemon tests observe by acknowledgement, journal or a bounded window

Status: Accepted

## Decision

A test that drives a real Daemon never sleeps to let a change settle. It waits on one of three observations:

- An acknowledgement: a completed Daemon round trip fences every earlier shim call, and an accepted marker bounds the Event stream.
- The model journal: a note that reaches the model in a later request is awaited as that request, not as an Idle event.
- A bounded window, only for a negative claim (no extra Digest, no extra turn) that has no completion event.

Receipts that can follow a turn's Idle edge, such as transcript notes, are polled on the Rail, not awaited as one more Idle event. A check that a state is transient (Missing, then Up) reads Events across the Daemon's full default deadline, never one final tree read.

## Considered

- A fixed sleep before each read: slow on a quick runner, flaky on a loaded one.
- Awaiting the next Idle event: it may never follow, so the test hangs to its deadline.
- One final tree read: it misses a transient state.

## Why

Each observation names the event that makes the next read valid. A sleep names a duration instead, and the duration is wrong on some runner. Only a negative claim has nothing to await, so only it takes a window, and the window is bounded.

## Notes

Rule 10 of `AGENTS.md` already rejects tests that run long on CI without a named process or clock. A harness start waits `BOUND`, or `REAL_BOUND` when a real Claude runs.
