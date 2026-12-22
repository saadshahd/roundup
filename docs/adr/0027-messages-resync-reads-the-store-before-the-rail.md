# The Messages resync reads the store before the Rail

Status: Accepted

## Decision

- On a Rail change, `resync` (`crates/messages/src/resync.rs`) reads the open receivers first, then the Rail, then what the store holds for each Rail row.
- It leaves a Rail row alone when `settled` says `reconcile_node_into` would change nothing. The two share `ending`, `reopens`, `reopened` and `reconciled`, so one rule decides both.
- A partial index keeps receivers that a removal ended out of the first read. Nothing is kept in memory between passes.

## Why

An open receiver missing from the Rail is ended as removed. With the Rail read first, an Agent added between the two reads would be open, missing from the older Rail, and ended while it runs.

## Notes

Acceptance: RC8901l, OC11664a, OC11664b in `scenarios/`.
