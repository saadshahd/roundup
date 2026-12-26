import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";

export type Renumbering = ReadonlyMap<string, string | null>;

export const renumbering = (prior: readonly TerminalInfo[], listed: readonly TerminalInfo[]): Renumbering => {
  const byIncarnation = new Map(listed.map(terminal => [terminal.incarnation, terminal.id]));
  const moves = new Map<string, string | null>();

  for (const terminal of prior) {
    const now = byIncarnation.get(terminal.incarnation) ?? null;

    if (now !== terminal.id) moves.set(terminal.id, now);
  }

  const renamed = [...moves.values()].some(id => id !== null) || listed.some(terminal => moves.has(terminal.id));

  return renamed ? moves : new Map();
};

export const renumbered = (moves: Renumbering, id: string): string | null => moves.has(id) ? moves.get(id) ?? null : id;
