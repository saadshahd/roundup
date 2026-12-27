import { createSignal } from "solid-js";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";

export type Renumbering = ReadonlyMap<string, string | null>;

export type Numbered = Pick<TerminalInfo, "id" | "incarnation">;

export const renumbering = (prior: readonly Numbered[], listed: readonly Numbered[]): Renumbering => {
  const byId = new Map(listed.map(terminal => [terminal.id, terminal.incarnation]));
  const byIncarnation = new Map(listed.map(terminal => [terminal.incarnation, terminal.id]));
  const moves = new Map<string, string | null>();

  for (const terminal of prior) {
    if (byId.get(terminal.id) !== terminal.incarnation) moves.set(terminal.id, byIncarnation.get(terminal.incarnation) ?? null);
  }

  const renamed = [...moves].some(([id, now]) => now !== null || byId.has(id));

  return renamed ? moves : new Map();
};

export const renumbered = (moves: Renumbering, id: string): string | null => moves.has(id) ? moves.get(id) ?? null : id;

export const withExits = (exited: Readonly<Record<string, number | null>>, moves: Renumbering, listed: readonly TerminalInfo[]) => ({
  ...Object.fromEntries(Object.entries(exited).filter(([id]) => !moves.has(id))),
  ...Object.fromEntries(listed.flatMap(terminal => terminal.running ? [] : [[terminal.id, terminal.exit_code] as const])),
});

export type TerminalNumbering = {
  terminalsRead(): boolean;
  terminalsSettling(): boolean;
  onRenumber(listener: (moves: Renumbering) => void): () => void;
};

export const createRenumberFeed = () => {
  const [settling, setSettling] = createSignal(false);
  const [read, setRead] = createSignal(false);
  const listeners = new Set<(moves: Renumbering) => void>();

  return {
    settling,
    read,
    first: (work: Promise<void>): Promise<void> => work.finally(() => setRead(true)),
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
