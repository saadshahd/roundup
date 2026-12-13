# The Contract fingerprint is hashed once per process

Status: Accepted

## Decision

`fingerprint()` computes the hash of `METHODS` on first use and returns a clone of the cached string after that, so `daemon.ping` allocates and sorts nothing.

## Considered

- Hashing on every `daemon.ping`: not adopted. `METHODS` is immutable, so each call repeats the same allocation and sort.

## Why

Rule 7 holds ping latency. Eleven alternating PR and `main` samples (#2549) measured ping p95 at 0.158 ms and 0.138 ms.

## Notes

Lives in `crates/contracts/src/methods.rs`. The code carries no pointer to this record.
