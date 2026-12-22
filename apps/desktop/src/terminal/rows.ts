import type { IBuffer, IBufferLine } from "@xterm/xterm";

/** Policy: rows read each way to join one wrapped line, as the GPU Terminal's link scan reads. */
const WRAP_ROWS = 64;

/** The buffer's row, or undefined outside it: xterm's own `getLine` starts again at row 0 past the end of a full buffer. */
export const rowAt = (buffer: IBuffer, row: number): IBufferLine | undefined => (row >= 0 && row < buffer.length ? buffer.getLine(row) : undefined);

/** The first row of the wrapped line that holds `row`, at most `WRAP_ROWS` up. */
export const wrapStart = (buffer: IBuffer, row: number): number => {
  const top = Math.max(0, row - WRAP_ROWS);
  let first = row;

  while (first > top && rowAt(buffer, first)?.isWrapped) first--;

  return first;
};

/** The last row of the wrapped line that holds `row`, at most `WRAP_ROWS` down. */
export const wrapEnd = (buffer: IBuffer, row: number): number => {
  let last = row;

  while (last < row + WRAP_ROWS && rowAt(buffer, last + 1)?.isWrapped) last++;

  return last;
};
