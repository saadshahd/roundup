import type { Terminal } from "@xterm/xterm";
import { rowAt, wrapEnd, wrapStart } from "./rows";

export type PlayLine = { row: number; column: number; span: number; command: string };

const spelled = (text: string, commands: ReadonlySet<string>): string | null => {
  const line = text.trim();

  for (const candidate of [line, line.replace(/^\$ /, "")]) if (candidate !== "" && commands.has(candidate)) return candidate;

  return null;
};

type Logical = { first: number; last: number; text: string };

const logicalLines = (terminal: Pick<Terminal, "buffer" | "rows">): Logical[] => {
  const buffer = terminal.buffer.active;
  const logical: Logical[] = [];
  let first = wrapStart(buffer, buffer.viewportY);
  const end = buffer.viewportY + terminal.rows;

  while (first < end) {
    const last = wrapEnd(buffer, first);
    let text = "";

    for (let row = first; row <= last; row++) text += rowAt(buffer, row)?.translateToString(row === last) ?? "";

    logical.push({ first, last, text });
    first = last + 1;
  }

  return logical;
};

const chain = (logical: readonly Logical[], at: number, commands: ReadonlySet<string>): { upTo: number; command: string } | null => {
  let joined = "";
  let match: { upTo: number; command: string } | null = null;

  for (let to = at; to < logical.length; to++) {
    const text = (logical[to]?.text ?? "").trim();
    const open = text.endsWith("\\");
    const part = (to === at ? text : text.replace(/^\$ /, "")).replace(/\\$/, "").trim();

    joined = to === at ? part : `${joined} ${part}`;

    const command = open ? null : spelled(joined, commands);

    if (command !== null) match = { upTo: to, command };

    if (!open) break;
  }

  return match;
};

const resolve = (logical: readonly Logical[], at: number, commands: ReadonlySet<string>): { command: string; upTo: number } | null => {
  const start = logical[at];

  if (!start) return null;

  const match = chain(logical, at, commands);
  const single = match === null || match.upTo === at ? spelled(start.text, commands) : null;
  const command = single ?? match?.command ?? null;

  return command === null ? null : { command, upTo: match?.upTo ?? at };
};

export const playLines = (terminal: Pick<Terminal, "buffer" | "rows">, printed: readonly string[]): PlayLine[] => {
  if (printed.length === 0) return [];

  const commands = new Set(printed);
  const viewportY = terminal.buffer.active.viewportY;
  const end = viewportY + terminal.rows;
  const logical = logicalLines(terminal);
  const found: PlayLine[] = [];

  for (let at = 0; at < logical.length; at++) {
    const hit = resolve(logical, at, commands);

    if (hit === null) continue;

    const top = Math.max(logical[at]?.first ?? 0, viewportY);
    const last = logical[hit.upTo]?.last ?? 0;

    const column = (logical[at]?.text ?? "").search(/\S/);

    if (last >= viewportY) found.push({ row: top - viewportY, column, span: Math.min(last, end - 1) - top + 1, command: hit.command });

    at = hit.upTo;
  }

  return found;
};
