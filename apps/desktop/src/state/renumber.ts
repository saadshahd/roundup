import { createSignal } from "solid-js";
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

export const withExits = (exited: Readonly<Record<string, number | null>>, moves: Renumbering, listed: readonly TerminalInfo[]) => ({
  ...Object.fromEntries(Object.entries(exited).filter(([id]) => !moves.has(id))),
  ...Object.fromEntries(listed.flatMap(terminal => terminal.running ? [] : [[terminal.id, terminal.exit_code] as const])),
});

export const createRenumberFeed = () => {
  const [settling, setSettling] = createSignal(false);
  const listeners = new Set<(moves: Renumbering) => void>();

  return {
    settling,
    track: (work: Promise<void>): Promise<void> => {
      setSettling(true);

      return work.finally(() => setSettling(false));
    },
    reconcile: (prior: readonly TerminalInfo[], listed: readonly TerminalInfo[]): Renumbering => {
      const moves = renumbering(prior, listed);

      if (moves.size > 0) for (const listener of listeners) listener(moves);

      return moves;
    },
    subscribe: (listener: (moves: Renumbering) => void): (() => void) => {
      listeners.add(listener);

      return () => { listeners.delete(listener); };
    },
  };
};
