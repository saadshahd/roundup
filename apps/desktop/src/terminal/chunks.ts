/** Output bytes queued for one Terminal, each at the offset of its first byte in the stream. */
export type Backlog = {
  offsets: number[];
  chunks: Uint8Array[];
  head: number;
  queued: number;
};

const NONE = new Uint8Array();

export const createBacklog = (): Backlog => ({ offsets: [], chunks: [], head: 0, queued: 0 });

export const waiting = (backlog: Backlog): number => backlog.chunks.length - backlog.head;

export const firstOffset = (backlog: Backlog): number | undefined => backlog.offsets[backlog.head];

export const firstEnd = (backlog: Backlog): number => (backlog.offsets[backlog.head] ?? 0) + (backlog.chunks[backlog.head]?.length ?? 0);

export const pushChunk = (backlog: Backlog, offset: number, bytes: Uint8Array): void => {
  backlog.offsets.push(offset);
  backlog.chunks.push(bytes);
  backlog.queued += bytes.length;
};

export const clearBacklog = (backlog: Backlog): void => {
  backlog.offsets.length = 0;
  backlog.chunks.length = 0;
  backlog.head = 0;
  backlog.queued = 0;
};

export const takeFirst = (backlog: Backlog): void => {
  const bytes = backlog.chunks[backlog.head];

  if (!bytes) return;

  backlog.queued -= bytes.length;
  backlog.head += 1;

  if (backlog.head === backlog.chunks.length) clearBacklog(backlog);
  else if (backlog.head >= 256 && backlog.head * 2 >= backlog.chunks.length) {
    backlog.offsets.copyWithin(0, backlog.head);
    backlog.chunks.copyWithin(0, backlog.head);
    backlog.offsets.length -= backlog.head;
    backlog.chunks.length -= backlog.head;
    backlog.head = 0;
  }
};

/**
 * The next bytes to parse from offset `after`, at most `limit`: the head of the queue, topped up from the
 * chunks that follow it without a gap. Small output events share one parse budget; one event per frame would
 * stretch an ordinary burst over hundreds of frames (X14). Whatever is returned leaves the queue, so the
 * caller's offset advances by the returned length. The head must hold `after`.
 */
export const nextChunk = (backlog: Backlog, after: number, limit: number): Uint8Array => {
  const offset = firstOffset(backlog);
  const first = backlog.chunks[backlog.head];

  if (offset === undefined || !first) return NONE;

  const end = firstEnd(backlog);
  let bytes = first.subarray(after - offset, after - offset + limit);

  after += bytes.length;

  if (after === end) takeFirst(backlog);

  if (bytes.length < limit && firstOffset(backlog) === after) {
    const combined = new Uint8Array(Math.min(limit, bytes.length + backlog.queued));
    let length = bytes.length;

    combined.set(bytes);

    for (let next = backlog.chunks[backlog.head]; next && length < combined.length && firstOffset(backlog) === after; next = backlog.chunks[backlog.head]) {
      const part = next.subarray(0, combined.length - length);

      combined.set(part, length);
      length += part.length;
      after += part.length;

      if (part.length === next.length) takeFirst(backlog);
      else break;
    }

    bytes = combined.subarray(0, length);
  }

  return bytes;
};
