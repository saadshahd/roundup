import type { Turn as ViewedTurn } from "@contracts/terminal/Turn";
import { copy } from "./copy";
import type { IDisposable, IMarker, Terminal } from "@xterm/xterm";
import { rowAt } from "./rows";

export type TurnRows = { first: number; last: number; exit: number | null; cwd: string | null; command: string | null };

type Turn = {
  start: IMarker;
  end: IMarker | null;
  endColumn: number;
  exit: number | null;
  cwd: string | null;
  command: string | null;
};

type Drawn = { top: string; height: string; label: string };

type Strip = { gutter: HTMLButtonElement; drawn: Drawn | null };

type Gutters<T, K> = { turns: () => readonly T[]; key: (turn: T) => K; rows: (turn: T) => TurnRows; select: (first: number, last: number) => void };

const directoryOf = (data: string): string | null => {
  try {
    const url = new URL(data);

    return url.protocol === "file:" ? decodeURIComponent(url.pathname) : null;
  } catch {
    return null;
  }
};

const firstReaching = (count: number, endOf: (index: number) => number, top: number): number => {
  let low = 0;
  let high = count;

  while (low < high) {
    const middle = (low + high) >> 1;

    if (endOf(middle) < top) low = middle + 1;
    else high = middle;
  }

  return low;
};

const newStrip = (choose: (shift: boolean) => void): HTMLButtonElement => {
  const strip = document.createElement("button");

  strip.type = "button";
  strip.className = "turn-gutter";
  strip.tabIndex = -1;
  strip.addEventListener("mousedown", (press) => press.preventDefault());
  strip.addEventListener("click", (click) => choose(click.shiftKey));

  return strip;
};

const paint = (strip: HTMLElement, last: Drawn | null, next: Drawn) => {
  if (last?.label !== next.label) strip.setAttribute("aria-label", next.label);

  if (last?.top !== next.top) strip.style.top = next.top;

  if (last?.height !== next.height) strip.style.height = next.height;
};

const drawnAt = (terminal: Terminal, at: TurnRows, top: number): Drawn => {
  const first = Math.max(at.first, top);
  const last = Math.min(at.last, top + terminal.rows - 1);
  const command = rowAt(terminal.buffer.active, at.first)?.translateToString(true).trim() || at.command;

  return {
    top: `${100 * (first - top) / terminal.rows}%`,
    height: `${100 * (last - first + 1) / terminal.rows}%`,
    label: command ? `${copy.selectCommand}: ${command}` : copy.selectCommand,
  };
};

const lastPrinted = (terminal: Terminal): number => {
  const buffer = terminal.buffer.active;
  const cursor = buffer.baseY + buffer.cursorY;

  return buffer.cursorX === 0 ? cursor - 1 : cursor;
};

const createGutters = <T, K>(terminal: Terminal, { turns, key, rows, select }: Gutters<T, K>) => {
  let anchor: K | null = null;
  let strips: HTMLElement | null = null;
  let shown = new Map<K, Strip>();

  const choose = (index: number, extend: boolean) => {
    const known = turns();
    const turn = known[index];

    if (!turn) return;

    const base = extend && anchor !== null ? known.findIndex((each) => key(each) === anchor) : -1;
    const [from, to] = base < 0 ? [index, index] : [Math.min(base, index), Math.max(base, index)];

    if (base < 0) anchor = key(turn);

    select(rows(known[from]!).first, rows(known[to]!).last);
  };

  const stripsIn = (screen: HTMLElement): HTMLElement => {
    if (strips?.parentElement === screen) return strips;

    strips = document.createElement("div");
    strips.className = "turn-strips";
    strips.setAttribute("data-turn-strips", "");
    screen.append(strips);

    return strips;
  };

  const turnsBetween = (top: number, bottom: number): T[] => {
    const known = turns();
    const from = firstReaching(known.length, (at) => rows(known[at]!).last, top);
    const past = firstReaching(known.length, (at) => rows(known[at]!).first, bottom + 1);

    return known.slice(from, past);
  };

  const stripFor = (name: K): Strip =>
    shown.get(name) ?? { gutter: newStrip((shift) => choose(turns().findIndex((each) => key(each) === name), shift)), drawn: null };

  const draw = () => {
    const screen = terminal.element?.querySelector<HTMLElement>(".xterm-screen");

    if (!screen || terminal.rows === 0) return;

    const host = stripsIn(screen);
    const top = terminal.buffer.active.viewportY;
    const visible = new Map<K, Strip>();

    for (const turn of turnsBetween(top, top + terminal.rows - 1)) {
      const strip = stripFor(key(turn));
      const next = drawnAt(terminal, rows(turn), top);

      visible.set(key(turn), strip);
      paint(strip.gutter, strip.drawn, next);
      strip.drawn = next;

      if (strip.gutter.parentElement !== host) host.append(strip.gutter);
    }

    for (const [name, { gutter }] of shown) if (!visible.has(name)) gutter.remove();

    shown = visible;
  };

  const rendered = terminal.onRender(draw);

  return {
    draw,
    turns: (): TurnRows[] => turns().map(rows),
    selectTurn: choose,
    dispose: () => {
      rendered.dispose();
      strips?.remove();
    },
  };
};

export const attachViewedTurns = (terminal: Terminal, turns: () => readonly ViewedTurn[], select: (first: number, last: number) => void) => {
  const lastRow = (first: number): number => {
    const buffer = terminal.buffer.active;

    return buffer.viewportY < buffer.baseY ? buffer.length - 1 : Math.max(first, lastPrinted(terminal));
  };

  return createGutters(terminal, { turns, select, key: ({ first }) => first, rows: (turn) => ({ ...turn, last: turn.last ?? lastRow(turn.first) }) });
};

export const attachTurns = (terminal: Terminal, select: (first: number, last: number) => void) => {
  const turns: Turn[] = [];
  let cwd: string | null = null;
  let typing: { at: IMarker; column: number } | null = null;
  const listeners: IDisposable[] = [];

  const lastRow = (turn: Turn): number => {
    const first = turn.start.line;

    if (turn.end === null) return Math.max(first, lastPrinted(terminal));

    return Math.max(first, turn.endColumn === 0 ? turn.end.line - 1 : turn.end.line);
  };

  const rows = (turn: Turn): TurnRows => ({ first: turn.start.line, last: lastRow(turn), exit: turn.exit, cwd: turn.cwd, command: turn.command });

  const gutters = createGutters(terminal, { turns: () => turns, select, key: (turn) => turn, rows });

  const drop = (turn: Turn) => {
    const index = turns.indexOf(turn);

    if (index >= 0) turns.splice(index, 1);

    turn.end?.dispose();
  };

  const commandText = (row: number, column: number): string | null => {
    const buffer = terminal.buffer.active;
    const last = buffer.baseY + buffer.cursorY;
    const lines: string[] = [];

    for (let at = row; at <= last; at += 1) {
      const text = rowAt(buffer, at)?.translateToString(true, at === row ? column : 0, at === last ? buffer.cursorX : undefined) ?? "";

      lines.push(text);
    }

    return lines.join("\n").trim() || null;
  };

  const open = (): Turn | null => {
    const turn = turns[turns.length - 1];

    return turn !== undefined && turn.end === null ? turn : null;
  };

  const mark = (data: string): boolean => {
    const [kind, value] = data.split(";");
    const line = terminal.registerMarker(0);

    if (!line) return true;

    if (kind === "A") {
      const previous = open();

      if (previous) {
        previous.end = line;
        previous.endColumn = terminal.buffer.active.cursorX;
      }

      const turn: Turn = { start: line, end: null, endColumn: 0, exit: null, cwd: null, command: null };

      line.onDispose(() => drop(turn));
      turns.push(turn);
      gutters.draw();
    } else if (kind === "B") {
      typing?.at.dispose();
      typing = { at: line, column: terminal.buffer.active.cursorX };
    } else if (kind === "C") {
      const turn = open();

      if (turn) {
        turn.cwd = cwd;
        turn.command = typing ? commandText(typing.at.line, typing.column) : null;
      }

      typing?.at.dispose();
      typing = null;
      line.dispose();
    } else if (kind === "D") {
      const turn = open();

      if (turn) {
        turn.end = line;
        turn.endColumn = terminal.buffer.active.cursorX;
        turn.exit = value === undefined || value === "" ? null : Number(value);
        gutters.draw();
      } else line.dispose();
    } else line.dispose();

    return true;
  };

  listeners.push(
    terminal.parser.registerOscHandler(133, mark),
    terminal.parser.registerOscHandler(7, (data) => {
      cwd = directoryOf(data) ?? cwd;

      return true;
    }),
  );

  return {
    ...gutters,
    dispose: () => {
      listeners.forEach((listener) => listener.dispose());
      gutters.dispose();
      [...turns].forEach(drop);
    },
  };
};
