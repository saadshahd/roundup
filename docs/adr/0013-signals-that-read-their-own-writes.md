# Changes signals read their own writes

Status: Accepted

## Decision

The Changes view keeps a signal whose reads return what was last written (`readYourWrites.ts`). A note form keeps what its last edit wrote in a `written` value, so a retained form carries it.

## Considered

- Plain Solid signals: reads lag writes until the next flush, so a call that follows its own write sees the old value.

## Why

With rc.21 of the reactive library, a read after a write returns the old value until flush. A call that follows its own write, and a retained note form, would then lose the last edit. The wrapper still tracks the signal, so a reader shows the new value once the write settles.

## Notes

Remove the wrapper when a release of the library reads its own writes.

The send guard in `pads/unsentNotes.ts` is synchronous, because a signal write is not read back until the next flush.

`state/rail.ts` reads with `latest`, because async work can hold back a refresh's write and hide the row it fetched.
