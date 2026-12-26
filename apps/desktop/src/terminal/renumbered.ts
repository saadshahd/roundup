import type { Renumbering } from "../state/renumber";
import type { Emulator } from "./emulator";
import { VIEWED } from "./handles";

type Forgettable = {
  watches: { unseen(id: string): boolean; markUnseen(id: string, on: boolean, carried?: boolean): void; stop(id: string): Promise<void> | void; setBubbled(id: string, on: boolean): void };
  handles: { set(id: string, handle: typeof VIEWED, on: boolean): void };
  failures: { dismiss(id: string): void };
  discard(id: string, forget: boolean): void;
};

const forgetRenumbered = ({ watches, handles, failures, discard }: Forgettable) => (moves: Renumbering): void => {
  const carried: string[] = [];

  for (const [id, now] of moves) {
    if (watches.unseen(id)) {
      watches.markUnseen(id, false);

      if (now !== null) carried.push(now);
    }

    void watches.stop(id);
    watches.setBubbled(id, false);
    handles.set(id, VIEWED, false);
    failures.dismiss(id);
    discard(id, true);
  }

  for (const id of carried) watches.markUnseen(id, true, true);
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
