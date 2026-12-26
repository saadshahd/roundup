import { createEffect, createMemo, createSignal, onCleanup, untrack } from "solid-js";
import type { Accessor, Setter } from "solid-js";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { captureFocus, focusTarget } from "../keys/focus";
import { renumbered } from "../state/renumber";
import type { Renumbering } from "../state/renumber";
import { focusedId } from "./focus";

type Leaving = { focus: ReturnType<typeof captureFocus>; id: string | null; tab: boolean };

type Follow<Wanted extends { id: string }> = {
  rail: { onRenumber(listener: (moves: Renumbering) => void): () => void };
  shown: Accessor<readonly TerminalInfo[]>;
  model: { renumber(moves: Renumbering): void; setWanted: Setter<Wanted | null> };
  setFromRoot: Setter<readonly { id: string; listed: boolean }[]>;
  setOpenedHere: Setter<readonly string[]>;
  setEditing: Setter<{ id: string } | null>;
  lastFocused(moves: Renumbering): void;
  focusItem(id: string): void;
};

export const followRenumber = <Wanted extends { id: string }>({ rail, shown, model, setFromRoot, setOpenedHere, setEditing, lastFocused, focusItem }: Follow<Wanted>): void => {
  const [leaving, setLeaving] = createSignal<Leaving | null>(null);

  onCleanup(rail.onRenumber(moves => {
    const active = document.activeElement;
    const focusedHere = focusedId(active);

    if (focusedHere !== null && active?.isConnected) {
      const order = untrack(shown).map(terminal => terminal.id);
      const now = renumbered(moves, focusedHere);
      const after = order.slice(order.indexOf(focusedHere) + 1).map(id => renumbered(moves, id)).find(id => id !== null);
      const before = order.slice(0, order.indexOf(focusedHere)).map(id => renumbered(moves, id)).findLast(id => id !== null);

      setLeaving({ focus: captureFocus(true), id: now ?? after ?? before ?? null, tab: now === null });
    }

    model.renumber(moves);
    setFromRoot(prior => prior.flatMap(root => {
      const id = renumbered(moves, root.id);

      return id === null ? [] : [{ ...root, id }];
    }));
    setOpenedHere(prior => prior.flatMap(id => renumbered(moves, id) ?? []));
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
