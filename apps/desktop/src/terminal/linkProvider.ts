import type { IBufferRange, ILink, ILinkProvider, Terminal } from "@xterm/xterm";
import { findTargets } from "./links";
import type { Printed } from "./links";
import { rowAt, wrapEnd, wrapStart } from "./rows";

type Cell = { y: number; x: number; width: number };

/** One logical line: the rows a long line wrapped over, as text, with the cell each character came from. */
const logicalLine = (terminal: Pick<Terminal, "buffer" | "cols">, y: number): { text: string; cells: Cell[] } | null => {
  const buffer = terminal.buffer.active;
  const last = wrapEnd(buffer, y - 1) + 1;
  let text = "";
  const cells: Cell[] = [];

  for (let row = wrapStart(buffer, y - 1) + 1; row <= last; row++) {
    const line = rowAt(buffer, row - 1);

    if (!line) break;

    for (let x = 0; x < terminal.cols; x++) {
      const cell = line.getCell(x);

      if (!cell || cell.getWidth() === 0) continue;

      const chars = cell.getChars() || " ";

      for (let unit = 0; unit < chars.length; unit++) {
        text += chars.charAt(unit);
        cells.push({ y: row, x: x + 1, width: cell.getWidth() });
      }
    }
  }

  return cells.length > 0 ? { text, cells } : null;
};

type Row = { y: number; cells: Cell[]; text: string };

const boxRow = (terminal: Pick<Terminal, "buffer" | "cols">, y: number): Row | null => {
  const line = rowAt(terminal.buffer.active, y - 1);

  if (!line) return null;

  const chars: { char: string; cell: Cell }[] = [];

  for (let x = 0; x < terminal.cols; x++) {
    const cell = line.getCell(x);

    if (cell && cell.getWidth() > 0) chars.push({ char: cell.getChars() || " ", cell: { y, x: x + 1, width: cell.getWidth() } });
  }

  const text = chars.map(({ char }) => char).join("");
  const match = /^\s*[│┃]\s*(\S.*?)\s*[│┃]\s*$/.exec(text);

  if (!match?.[1] || /[│┃]/.test(match[1])) return null;

  const offset = text.indexOf(match[1], text.search(/[│┃]/) + 1);
  const kept = chars.slice(offset, offset + match[1].length);

  return { y, cells: kept.map(({ cell }) => cell), text: match[1] };
};

/** Policy: box rows read each way to join one address, as the GPU Terminal's link scan reads. */
const BOX_ROWS = 8;

const OPEN_ADDRESS = /roundup:\/\/\S*$/i;

const boxedLine = (terminal: Pick<Terminal, "buffer" | "cols">, y: number): { text: string; cells: Cell[] } | null => {
  if (!boxRow(terminal, y)) return null;

  let first = y;

  while (first > y - BOX_ROWS && boxRow(terminal, first - 1)) first--;

  let text = "";
  const cells: Cell[] = [];

  for (let row = first; row <= y + BOX_ROWS; row++) {
    const current = boxRow(terminal, row);

    if (!current) break;

    const last = cells.at(-1);

    if (last && !OPEN_ADDRESS.test(text)) {
      text += " ";
      cells.push(last);
    }

    text += current.text;
    cells.push(...current.cells);
  }

  return { text, cells };
};

const wrappedRange = (from: Cell, to: Cell): IBufferRange => ({
  start: { x: from.x, y: from.y },
  end: { x: to.x + to.width - 1, y: to.y },
});

const boxedRange = (cells: Cell[], y: number): IBufferRange | null => {
  const own = cells.filter((cell) => cell.y === y);
  const head = own[0];
  const tail = own.at(-1);

  if (!head || !tail || head.x > tail.x) return null;

  return { start: { x: head.x, y }, end: { x: tail.x + tail.width - 1, y } };
};

/** U365: recognised ranges, including wrapped rows, shared by hover and activation. */
export const createLinkProvider = (
  terminal: Pick<Terminal, "buffer" | "cols">,
  open: (printed: Printed) => void,
): ILinkProvider => ({
  provideLinks: (y, callback) => {
    const boxed = boxedLine(terminal, y);
    const line = boxed ?? logicalLine(terminal, y);
    const links: ILink[] = [];

    for (const { start, end, printed } of line ? findTargets(line.text, true) : []) {
      const from = line?.cells[start];
      const to = line?.cells[end - 1];

      if (!line || !from || !to || y < from.y || y > to.y) continue;

      const range = boxed ? boxedRange(line.cells.slice(start, end), y) : wrappedRange(from, to);

      if (!range) continue;

      links.push({
        range,
        text: line.text.slice(start, end),
        decorations: { pointerCursor: true, underline: true },
        activate: (event) => {
          if (event.button === 0) open(printed);
        },
      });
    }

    callback(links.length > 0 ? links : undefined);
  },
});
