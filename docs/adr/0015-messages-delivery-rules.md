# Messages obey six delivery rules

Status: Accepted

## Decision

- Every Message to an Agent goes through the receiver's inbox, never typed into its Terminal input. A failed inbox check leaves the Message `pending`, and the next eligible event retries in id order.
- A Message the send path holds by its own rules (waiting for first input, an unready inbox, a busy receiver, a reserved restart) is never a delivery failure. Only an inbox write that failed, or a write with no receipt after four waits, is one. A write is never repeated in the same Attempt.
- A Message to the user is delivered at once, whatever Routes exist, because the user has no `idle` to wait on.
- A Route the user or an Extension set is never overridden by an Agent.
- Quiet digest notes alone start no Door turn. A turn that starts with a Message pending is that Message's turn, so a quiet note arriving after its write stays stored.
- A session restart is persisted before it crosses the program/input boundary, and an interrupted effect is never replayed.

## Considered

- Typing Messages into the Terminal: not adopted. It races with the user's own typing and gives no receipt.
- Counting a held Message as failed after a timeout: not adopted. The Rows would show a failure for a Message the receiver has not been eligible to take.
- Writing a late quiet note as a second Message: not adopted. It costs the Door a second turn.

## Why

The inbox gives a receipt, so a Message is delivered only when its transcript receipt arrives. A waiting Message and a failed one need different action from the user, so only a failed write counts as a failure. Replaying an interrupted restart could type the first prompt twice.

## Notes

Claude Code's inbox is the `--messaging-socket-path` socket: an `auth` line with the session's `peerToken`, then one NDJSON line per note, which the transcript records with an `origin` of kind `peer` under the `msg_id` sent. Claude Code wants a UUID `msg_id` and drops a second line carrying one it has taken up, so sending a failed batch again is safe. A note names the receiver's permission mode as `from-mode`, because a session whose mode differs from its sender's holds the note for approval. A spooled call cuts a string only above 8192 bytes, the longest Message body, so a valid body is never shortened.

Acceptance: B2, B5, B10, B50, B51, DCL1, DTC4, M14, U6248a, U6260a in `scenarios/`. The code carries no pointer to this record.
