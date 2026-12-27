import { createEffect, createMemo, createSignal } from "solid-js";
import { captureFocus } from "../keys/focus";
import { focusRow, rowIdContaining } from "./listModel";
import type { TodoRow } from "@contracts/todo/TodoRow";
import type { Standing } from "./standing";
import { treeRows, type NestedRow } from "./todoView";

const keepFocusOnMove = (leading: () => ReadonlySet<number>) => {
  createEffect(
    () => ({ leading: leading(), focused: rowIdContaining(document.activeElement) }),
    (now, before) => {
      const id = now.focused;

      if (id === undefined || !before || before.leading.has(id) === now.leading.has(id)) return;
      const focus = captureFocus();

      queueMicrotask(() => {
        if (document.activeElement === document.body) focus(() => { focusRow(id); });
      });
    },
  );
};

export const createPlaces = (input: { listed: () => readonly TodoRow[]; standings: () => ReadonlyMap<number, Standing>; loaded: () => boolean; key: () => string }) => {
  const [chosen, choose] = createSignal<{ key: string; open: boolean } | null>(null);

  const placed = createMemo<{ now: TodoRow[]; next: TodoRow[] }>(previous => {
    const byId = new Map(input.listed().map(todo => [todo.id, todo]));
    const now = [...input.standings().keys()].flatMap(id => byId.get(id) ?? []);

    previous?.now.forEach((todo, at) => {
      const finished = byId.get(todo.id);

      if (finished?.done) now.splice(at, 0, finished);
    });

    const leading = new Set(now.map(todo => todo.id));

    return { now, next: input.listed().filter(todo => !leading.has(todo.id)) };
  });

  keepFocusOnMove(createMemo(() => new Set(placed().now.map(todo => todo.id))));

  const nowRows = createMemo(() => placed().now.map((todo): NestedRow => ({ todo, level: 1, parent: null })));
  const nextRows = createMemo(() => treeRows(placed().next));

  const startsOpen = createMemo<{ key: string; open: boolean } | undefined>(previous => {
    const key = input.key();

    return previous?.key === key || !input.loaded() || input.listed().length === 0 ? previous : { key, open: placed().now.length === 0 };
  });

  const dependencyRows = createMemo(() => [...nowRows(), ...nextRows()]);

  return {
    placed,
    nowRows,
    nextRows,
    dependencyRows,
    groupOf: (todo: TodoRow) => placed().now.some(other => other.id === todo.id) ? "now" : "next",
    nextOpen: () => { const picked = chosen();

 return picked?.key === input.key() ? picked.open : startsOpen()?.open ?? false; },
    setNextOpen: (open: boolean) => choose({ key: input.key(), open }),
  };
};
