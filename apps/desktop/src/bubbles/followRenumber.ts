import { createEffect, createMemo, createSignal, onCleanup, untrack } from "solid-js";
import type { Accessor, Setter } from "solid-js";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { captureFocus, focusTarget } from "../keys/focus";
import { renumbered, renumbering } from "../state/renumber";
import type { Numbered, Renumbering } from "../state/renumber";
import type { BubblesAtExit, ConnectedProject } from "../state/connectedProject";
import type { placesStorage } from "./places";
import { focusedId } from "./focus";

type Leaving = { focus: ReturnType<typeof captureFocus>; id: string | null; tab: boolean };

type FromRoot = BubblesAtExit["fromRoot"][number];

type Store = ReturnType<typeof placesStorage>;

const leavingFor = (moves: Renumbering, order: readonly string[], { id, focus }: NonNullable<BubblesAtExit["focused"]>): Leaving => {
  const now = renumbered(moves, id);
  const after = order.slice(order.indexOf(id) + 1).map(each => renumbered(moves, each)).find(each => each !== null);
  const before = order.slice(0, order.indexOf(id)).map(each => renumbered(moves, each)).findLast(each => each !== null);

  return { focus, id: now ?? after ?? before ?? null, tab: now === null };
};

const rootsAfter = (moves: Renumbering, roots: readonly FromRoot[]): FromRoot[] => roots.flatMap(root => {
  const id = renumbered(moves, root.id);

  return id === null ? [] : [{ ...root, id }];
});

const idsAfter = (moves: Renumbering, ids: readonly string[]): string[] => ids.flatMap(id => renumbered(moves, id) ?? []);

export const resumeBubbles = ({ rail, drafts }: ConnectedProject, store: Store) => {
  const moves = untrack(() => renumbering(store.numbering(), rail.terminals()));
  const left = drafts.bubblesAtExit;

  drafts.bubblesAtExit = null;

  return {
    moves,
    leaving: left?.focused ? leavingFor(moves, left.order, left.focused) : null,
    fromRoot: rootsAfter(moves, left?.fromRoot ?? []),
    openedHere: idsAfter(moves, left?.openedHere ?? []),
    lastFocused: left === null || left.lastFocused === null ? null : renumbered(moves, left.lastFocused),
  };
};

const sameNumbering = (a: readonly Numbered[] | null, b: readonly Numbered[] | null): boolean =>
  a === b || (a !== null && b !== null && a.length === b.length && a.every((terminal, at) => terminal.id === b[at]?.id && terminal.incarnation === b[at]?.incarnation));

type Follow<Wanted extends { id: string }> = {
  connected: ConnectedProject;
  store: Store;
  shown: Accessor<readonly TerminalInfo[]>;
  model: { renumber(moves: Renumbering): void; setWanted: Setter<Wanted | null> };
  leaving: Leaving | null;
  setFromRoot: Setter<readonly FromRoot[]>;
  setOpenedHere: Setter<readonly string[]>;
  setEditing: Setter<{ id: string } | null>;
  atExit(): Pick<BubblesAtExit, "fromRoot" | "openedHere" | "lastFocused">;
  lastFocused(moves: Renumbering): void;
  focusItem(id: string): void;
};

export const followRenumber = <Wanted extends { id: string }>({ connected, store, shown, model, leaving: resumed, setFromRoot, setOpenedHere, setEditing, atExit, lastFocused, focusItem }: Follow<Wanted>): void => {
  const { rail, drafts } = connected;
  const [leaving, setLeaving] = createSignal<Leaving | null>(resumed);

  createEffect(connected.daemonExit, exit => {
    if (exit === null) return;

    const id = focusedId();

    drafts.bubblesAtExit = untrack(() => ({ ...atExit(), order: shown().map(terminal => terminal.id), focused: id === null ? null : { id, focus: captureFocus() } }));

    if (exit.recovery === undefined) store.clear();
  });

  createEffect(
    createMemo(() => connected.daemonExit() !== null ? null : rail.terminals(), { equals: sameNumbering }),
    listed => { if (listed !== null) store.number(listed); },
  );

  onCleanup(rail.onRenumber(moves => {
    const active = document.activeElement;
    const focusedHere = focusedId(active);

    if (focusedHere !== null && active?.isConnected) {
      setLeaving(leavingFor(moves, untrack(shown).map(terminal => terminal.id), { id: focusedHere, focus: captureFocus(true) }));
    }

    model.renumber(moves);
    setFromRoot(prior => rootsAfter(moves, prior));
    setOpenedHere(prior => idsAfter(moves, prior));
    lastFocused(moves);
    model.setWanted(prior => {
      const id = prior === null ? null : renumbered(moves, prior.id);

      return prior === null || id === null ? null : { ...prior, id };
    });
    setEditing(prior => prior !== null && moves.has(prior.id) ? null : prior);
  }));

  createEffect(
    createMemo(() => {
      const target = leaving();

      return target !== null && (target.id === null || shown().some(terminal => terminal.id === target.id)) ? target : null;
    }),
    target => {
      if (target === null) return;

      queueMicrotask(() => {
        if (leaving() !== target) return;

        setLeaving(null);
        target.focus(() => untrack(() => {
          if (target.id === null) focusTarget("terminal.new")?.focus();
          else if (target.tab) focusTarget(`bubble.${target.id}.tab`)?.focus();
          else focusItem(target.id);
        }));
      });
    },
  );
};
