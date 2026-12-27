import type { FakeApp } from "./fakeApp";
import type { TextPlace } from "@contracts/terminal/TextPlace";
import type { Turn } from "@contracts/terminal/Turn";

export const present = <T>(value: T | null | undefined): T => {
  if (value === null || value === undefined) throw new Error("expected a value");

  return value;
};

type Row = { text: string; wraps: boolean };

type Frame = { cols: number; rows: Row[]; first: number; top: number; end: number; alt?: boolean; joined?: boolean; turns?: number; cursor?: { row: number; col: number }; modes?: string };

const wrap = (line: string, cols: number): Row[] => {
  const count = Math.max(1, Math.ceil(line.length / cols));

  return Array.from({ length: count }, (_, at) => ({ text: line.slice(at * cols, (at + 1) * cols), wraps: at < count - 1 }));
};

const paint = (rows: Row[]): string => {
  const cleared = rows.map((_, row) => `\x1b[${row + 1};1H\x1b[K`).join("");
  const printed = rows.map(({ text }, row) => rows[row - 1]?.wraps ? text : `\x1b[${row + 1};1H${text}`).join("");

  return cleared + printed;
};

export const cellOf = ({ text, width }: { text: string; width: number }): string => `\x1b]7504;${width};${text}\x07`;

export const frameOf = ({ cols, rows, first, top, end, alt = false, joined = false, turns = 0, cursor = { row: 0, col: 0 }, modes = "" }: Frame): string =>
  `\x1b[?2026h\x1b]7502;${cols};${rows.length};${first};${top};${end};${alt ? 1 : 0};${joined ? 1 : 0};${turns}\x07${modes}${paint(rows)}\x1b[${cursor.row + 1};${cursor.col + 1}H\x1b[?2026l`;

export const viewedTerminal = (id: string, { cols, rows, lines, dropped = 0 }: { cols: number; rows: number; lines: string[]; dropped?: number }) => {
  let kept = lines.flatMap((line) => wrap(line, cols));
  let place: number | null = null;
  let modes = "";
  let alt = false;
  let turns: Turn[] = [];
  let changes = 0;
  const end = () => dropped + Math.max(kept.length, rows);

  const frame = (): string => {
    const top = Math.max(dropped, Math.min(place ?? Infinity, end() - rows));
    const shown = Array.from({ length: rows }, (_, row) => kept[top - dropped + row] ?? { text: "", wraps: false });

    return frameOf({ cols, rows: shown, first: alt ? top : dropped, top, end: end(), alt, joined: !alt && top > dropped && kept[top - dropped - 1]?.wraps === true, turns: changes, modes });
  };

  const scroll = (line: number | null) => { place = line; };

  const text = ({ from, to }: { from: TextPlace; to: TextPlace }): string => kept
    .slice(from.line - dropped, to.line - dropped + 1)
    .map(({ text: row, wraps }, at, all) => row.slice(at === 0 ? from.col : 0, at === all.length - 1 ? to.col + 1 : cols) + (wraps || at === all.length - 1 ? "" : "\n"))
    .join("");

  return {
    frame,
    scroll,
    text,
    turns: () => turns,
    print: (line: string) => { kept = [...kept, ...wrap(line, cols)]; },
    modes: (next: string) => { modes = next; },
    alternate: (on: boolean) => { alt = on; },
    mark: (next: Turn[]) => {
      turns = next;
      changes += 1;
    },
    serve: (app: FakeApp): (() => void) => {
      app.views.set(id, { frame, scroll });
      app.handlers["terminal.text"] = (params) => ({ text: text(params) });
      app.handlers["terminal.turns"] = () => turns;

      return () => { app.emitOutput(id, frame()); };
    },
  };
};
