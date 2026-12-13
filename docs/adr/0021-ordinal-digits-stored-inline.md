# An Ordinal holds its digits inline

Status: Accepted

## Decision

`Ordinal` stores its decimal text in a fixed 19-byte array with a length, not in a `String`.

## Considered

- A heap `String`: not adopted. Each Rail node carries Ordinals, so every node would allocate.

## Why

A Rail of forty Workstreams must not allocate per node (R3696c).

## Notes

Lives in `crates/contracts/src/agent/ordinal.rs`. The code carries no pointer to this record.
