import { copy } from "./copy";
import type { IDisposable, IMarker, Terminal } from "@xterm/xterm";
import { rowAt } from "./rows";

/** U514: one command of a shell Terminal, as buffer rows from its prompt to its last line of output. */
export type TurnRows = { first: number; last: number; exit: number | null; cwd: string | null; command: string | null };

type Turn = {
  start: IMarker;
  /** The row after the output, or null while the command still runs. */
  end: IMarker | null;
  endColumn: number;
  exit: number | null;
  cwd: string | null;
  command: string | null;
  gutter: HTMLButtonElement | null;
  /** What the gutter last wrote, so a pass over the same view writes nothing. */
  drawn: { top: string; height: string; label: string } | null;
};

/** The directory an `OSC 7` names (`file://host/path`), or null when it is not one. */
const directoryOf = (data: string): string | null => {
  try {
    const url = new URL(data);

    return url.protocol === "file:" ? decodeURIComponent(url.pathname) : null;
  } catch {
    return null;
  }
};

/** The index of the first of `count` ordered entries whose last row reaches `top`; `endOf(index)` is that last row. */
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

/** A gutter strip; its click must not move the keyboard out of the Terminal. */
const newStrip = (choose: (shift: boolean) => void): HTMLButtonElement => {
  const strip = document.createElement("button");

  strip.type = "button";
  strip.className = "turn-gutter";
  strip.tabIndex = -1;
  strip.addEventListener("mousedown", (press) => press.preventDefault());
  strip.addEventListener("click", (click) => choose(click.shiftKey));

  return strip;
};

/** Writes only what differs from the last draw. */
const paint = (strip: HTMLElement, last: Turn["drawn"], next: NonNullable<Turn["drawn"]>) => {
  if (last?.label !== next.label) strip.setAttribute("aria-label", next.label);

  if (last?.top !== next.top) strip.style.top = next.top;

  if (last?.height !== next.height) strip.style.height = next.height;
};

/**
 * X15's shell marks as Turns. The Turns are xterm markers, so scrollback, resize and reflow move them,
 * and a Turn whose prompt scrolls out of the buffer is dropped with it. A Terminal that prints no mark has none.
 */
export const attachTurns = (terminal: Terminal, select: (first: number, last: number) => void) => {
  const turns: Turn[] = [];
  let cwd: string | null = null;
  /** Where the prompt ended (`B`), until the command starts (`C`). */
  let typing: { at: IMarker; column: number } | null = null;
  let anchor: Turn | null = null;
  const listeners: IDisposable[] = [];

  const lastRow = (turn: Turn): number => {
    const first = turn.start.line;

    if (turn.end === null) {
      const buffer = terminal.buffer.active;
      const cursor = buffer.baseY + buffer.cursorY;

      return Math.max(first, buffer.cursorX === 0 ? cursor - 1 : cursor);
    }

    return Math.max(first, turn.endColumn === 0 ? turn.end.line - 1 : turn.end.line);
  };

  const rows = (turn: Turn): TurnRows => ({ first: turn.start.line, last: lastRow(turn), exit: turn.exit, cwd: turn.cwd, command: turn.command });

  const drop = (turn: Turn) => {
    const index = turns.indexOf(turn);

    if (index >= 0) turns.splice(index, 1);

    if (anchor === turn) anchor = null;

    shown.delete(turn);

    turn.gutter?.remove();
    turn.end?.dispose();
  };

  let strips: HTMLElement | null = null;
  /** The Turns whose gutter the last pass drew, the only ones a later pass can need to take down. */
  let shown = new Set<Turn>();

  /**
   * The gutter: one strip per Turn, on each visible slice of its rows and left of the cell grid, so it covers no glyph,
   * `cols` stays what it is without it, and a Turn taller than the screen keeps a strip on every visible row.
   */
  const drawGutters = () => {
    const screen = terminal.element?.querySelector<HTMLElement>(".xterm-screen");

    if (!screen || terminal.rows === 0) return;

    if (!strips || strips.parentElement !== screen) {
      strips = document.createElement("div");
      strips.className = "turn-strips";
      strips.setAttribute("data-turn-strips", "");
      screen.append(strips);
    }

    const buffer = terminal.buffer.active;
    const top = buffer.viewportY;
    const bottom = top + terminal.rows - 1;

    // U6283e: Turns are in buffer order and do not overlap, so the pass starts at the first Turn that reaches the view
    // and stops past it; its cost is the Turns in view, not all the Turns.
    const low = firstReaching(turns.length, (index) => lastRow(turns[index]!), top);

    const visible = new Set<Turn>();

    for (let index = low; index < turns.length && turns[index]!.start.line <= bottom; index += 1) {
      const turn = turns[index]!;
      const first = Math.max(turn.start.line, top);
      const last = Math.min(lastRow(turn), bottom);

      if (first > last) continue;

      visible.add(turn);

      const strip = (turn.gutter ??= newStrip((shift) => choose(turn, shift)));

      const command = rowAt(buffer, turn.start.line)?.translateToString(true).trim();

      // Percentages of the strips' own height, which is the screen's: no layout read.
      const next = {
        top: `${100 * (first - top) / terminal.rows}%`,
        height: `${100 * (last - first + 1) / terminal.rows}%`,
        label: command ? `${copy.selectCommand}: ${command}` : copy.selectCommand,
      };

      paint(strip, turn.drawn, next);
      turn.drawn = next;

      if (strip.parentElement !== strips) strips.append(strip);
    }

    for (const turn of shown) {
      if (visible.has(turn)) continue;

      turn.gutter?.remove();
      turn.drawn = null;
    }

    shown = visible;
  };

  /** The text from the end of the prompt to the cursor, where the command starts running. */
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

  const choose = (turn: Turn, extend: boolean) => {
    const base = extend && anchor !== null && turns.includes(anchor) ? anchor : turn;
    const [from, to] = [turns.indexOf(base), turns.indexOf(turn)].sort((x, y) => x - y);

    anchor = base;
    select(turns[from!]!.start.line, lastRow(turns[to!]!));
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

      // A prompt printed while a command is "running" ends it without an exit code.
      if (previous) {
        previous.end = line;
        previous.endColumn = terminal.buffer.active.cursorX;
      }

      const turn: Turn = { start: line, end: null, endColumn: 0, exit: null, cwd: null, command: null, gutter: null, drawn: null };

      line.onDispose(() => drop(turn));
      turns.push(turn);
      drawGutters();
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
        drawGutters();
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
    // R21: flood scroll events fire per line. Reading layout and writing gutter
    // styles there forces layout during parsing; onRender covers output, scroll
    // and resize together, once the viewport has reached its final frame state.
    terminal.onRender(drawGutters),
  );

  return {
    turns: (): TurnRows[] => turns.map(rows),
    /** Selects Turn `index`; with `extend`, from the Turn last selected on its own through it, in order. */
    selectTurn: (index: number, extend: boolean) => {
      const turn = turns[index];

      if (turn) choose(turn, extend);
    },
    dispose: () => {
      listeners.forEach((listener) => listener.dispose());
      [...turns].forEach(drop);
      strips?.remove();
    },
  };
};
