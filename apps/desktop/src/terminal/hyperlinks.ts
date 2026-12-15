import type { ILink, Terminal } from "@xterm/xterm";
import type { Printed } from "./links";

const ALLOWED = /^(?:https?|roundup):\/\/\S/i;

type Cell = { hasExtendedAttrs(): number; extended: { urlId: number }; getChars(): string };

type Line = { isWrapped: boolean; loadCell(x: number, cell: Cell): Cell };

export type Core = { _bufferService: { buffer: { lines: { get(row: number): Line | undefined }; getNullCell(): Cell } }; _oscLinkService: { getLinkData(id: number): { uri: string } | undefined }; _linkProviderService: { linkProviders: unknown[] } };

export const trackHyperlinks = (terminal: Terminal & { _core: Core }, open: (printed: Printed) => void) => {
  const core = terminal._core;
  const work = core._bufferService.buffer.getNullCell();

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

  const at = (cell: { x: number; row: number }): ILink | null | undefined => {
    const id = idAt(cell.row, cell.x);

    if (!id) return undefined;

    const uri = core._oscLinkService.getLinkData(id)?.uri ?? "";

    if (!ALLOWED.test(uri)) return null;

    let fromRow = cell.row;
    let fromX = cell.x;

    for (;;) {
      while (fromX > 0 && idAt(fromRow, fromX - 1) === id) fromX--;

      if (fromX > 0 || !wrapped(fromRow) || idAt(fromRow - 1, terminal.cols - 1) !== id) break;
      fromRow--;
      fromX = terminal.cols - 1;
    }

    let toRow = cell.row;
    let toX = cell.x;

    for (;;) {
      while (toX < terminal.cols - 1 && idAt(toRow, toX + 1) === id) toX++;

      if (toX < terminal.cols - 1 || !wrapped(toRow + 1) || idAt(toRow + 1, 0) !== id) break;
      toRow++;
      toX = 0;
    }

    while (fromX < terminal.cols - 1 && blank(fromRow, fromX) && (fromRow < toRow || fromX < toX)) fromX++;

    while (toX > 0 && blank(toRow, toX) && (toRow > fromRow || toX > fromX)) toX--;

    return {
      range: { start: { x: fromX + 1, y: fromRow + 1 }, end: { x: toX + 1, y: toRow + 1 } },
      text: uri,
      activate: event => { if (event.button === 0) open({ kind: "url", url: uri }); },
    };
  };

  return { at };
};
