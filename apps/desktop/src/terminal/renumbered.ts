import type { Renumbering } from "../state/renumber";
import type { Emulator } from "./emulator";
import type { Unread } from "./unread";

type Forgettable = {
  unread: Pick<Unread, "viewing">;
  failures: { dismiss(id: string): void };
  discard(id: string, forget: boolean): void;
};

const forgetRenumbered = ({ unread, failures, discard }: Forgettable) => (moves: Renumbering): void => {
  for (const id of moves.keys()) {
    unread.viewing(id, false);
    failures.dismiss(id);
    discard(id, true);
  }
};

type Owned = { incarnation: string | undefined };

type Guarded<Holding extends Owned> = Forgettable & {
  rail: { terminals(): readonly { id: string; incarnation: string }[]; terminalsSettling(): boolean; onRenumber(listener: (moves: Renumbering) => void): () => void };
  holders: { get(id: string): Holding | undefined };
};

export const createIncarnationGuard = <Holding extends Owned>({ rail, holders, discard, ...forgettable }: Guarded<Holding>) => {
  const of = (id: string): string | undefined => rail.terminals().find(terminal => terminal.id === id)?.incarnation;

  const stale = (id: string, holder: Owned): boolean => {
    if (holder.incarnation !== undefined) return of(id) !== holder.incarnation;

    holder.incarnation = of(id);

    return false;
  };

  return {
    of,
    stop: rail.onRenumber(forgetRenumbered({ ...forgettable, discard })),
    live: (id: string, prepared?: Emulator): Holding | undefined => {
      const owned = holders.get(id);

      if (owned && !prepared && rail.terminals().length > 0 && stale(id, owned)) discard(id, true);

      return holders.get(id);
    },
    sendable: (id: string, holder: Owned): boolean => holders.get(id) === holder && !rail.terminalsSettling() && !stale(id, holder),
  };
};
