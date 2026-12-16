import type { ILink, Terminal } from "@xterm/xterm";
import type { Printed } from "./links";

const ALLOWED = /^(?:https?|roundup):\/\/\S/i;

type Cell = { hasExtendedAttrs(): number; extended: { urlId: number }; getChars(): string };

type Line = { isWrapped: boolean; loadCell(x: number, cell: Cell): Cell };

export type Core = { _bufferService: { buffer: { lines: { get(row: number): Line | undefined }; getNullCell(): Cell } }; _oscLinkService: { getLinkData(id: number): { uri: string } | undefined }; _linkProviderService: { linkProviders: unknown[] } };

export const trackHyperlinks = (terminal: Terminal & { _core: Core }, open: (printed: Printed) => void) => {
  const core = terminal._core;
  // SAFETY: getNullCell() returns the buffer's shared fill cell, so loading into it would corrupt later blank cells; a fresh instance of its class is the same shape.
  const work = new (core._bufferService.buffer.getNullCell().constructor as new () => Cell)();

  const idAt = (row: number, x: number): number => {
    const line = core._bufferService.buffer.lines.get(row);

    if (!line || x < 0 || x >= terminal.cols) return 0;

    const cell = line.loadCell(x, work);

    return cell.hasExtendedAttrs() ? cell.extended.urlId : 0;
  };

  const blank = (row: number, x: number) => {
    const line = core._bufferService.buffer.lines.get(row);

    const chars = line?.loadCell(x, work).getChars() ?? "";

    return chars === "" || chars === " ";
  };

  const wrapped = (row: number) => core._bufferService.buffer.lines.get(row)?.isWrapped ?? false;

  type Spot = { x: number; row: number };

  const origin = (cell: Spot, id: number): Spot => {
    const spot = { x: cell.x, row: cell.row };

    for (;;) {
      while (spot.x > 0 && idAt(spot.row, spot.x - 1) === id) spot.x--;

      if (spot.x > 0 || !wrapped(spot.row) || idAt(spot.row - 1, terminal.cols - 1) !== id) return spot;
      spot.row--;
      spot.x = terminal.cols - 1;
    }
  };

  const terminus = (cell: Spot, id: number): Spot => {
    const spot = { x: cell.x, row: cell.row };

    for (;;) {
      while (spot.x < terminal.cols - 1 && idAt(spot.row, spot.x + 1) === id) spot.x++;

      if (spot.x < terminal.cols - 1 || !wrapped(spot.row + 1) || idAt(spot.row + 1, 0) !== id) return spot;
      spot.row++;
      spot.x = 0;
    }
  };

  const trim = (from: Spot, to: Spot) => {
    while (from.x < terminal.cols - 1 && blank(from.row, from.x) && (from.row < to.row || from.x < to.x)) from.x++;

    while (to.x > 0 && blank(to.row, to.x) && (to.row > from.row || to.x > from.x)) to.x--;
  };

  const at = (cell: { x: number; row: number }): ILink | null | undefined => {
    const id = idAt(cell.row, cell.x);

    if (!id) return undefined;

    const uri = core._oscLinkService.getLinkData(id)?.uri ?? "";

    if (!ALLOWED.test(uri)) return null;

    const from = origin(cell, id);
    const to = terminus(cell, id);

    trim(from, to);

    return {
      range: { start: { x: from.x + 1, y: from.row + 1 }, end: { x: to.x + 1, y: to.row + 1 } },
      text: uri,
      activate: event => { if (event.button === 0) open({ kind: "url", url: uri }); },
    };
  };

  return { at };
};
