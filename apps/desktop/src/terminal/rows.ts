import type { IBuffer, IBufferLine } from "@xterm/xterm";

export const WRAP_ROWS = 64;

export const rowAt = (buffer: IBuffer, row: number): IBufferLine | undefined => (row >= 0 && row < buffer.length ? buffer.getLine(row) : undefined);

export const wrapStart = (buffer: IBuffer, row: number): number => {
  const top = Math.max(0, row - WRAP_ROWS);
  let first = row;

  while (first > top && rowAt(buffer, first)?.isWrapped) first--;

  return first;
};

export const wrapEnd = (buffer: IBuffer, row: number): number => {
  let last = row;

  while (last < row + WRAP_ROWS && rowAt(buffer, last + 1)?.isWrapped) last++;

  return last;
};
