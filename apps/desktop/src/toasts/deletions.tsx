import { onCleanup } from "solid-js";
import type { createTodoUndo, HistoryChange } from "../state/undo";
import { copy } from "./copy";
import type { ToastQueue } from "./queue";
import { UndoBody } from "./UndoBody";

type Deleted = Extract<HistoryChange, { kind: "deleted" }>;

const line = (change: Deleted) => {
  if (change.noun === "agents") return change.kept ? copy.clearedKept(change.names.length, change.kept) : copy.cleared(change.names.length);
  const [only, ...rest] = change.names;

  return only && !rest.length ? copy.deletedOne(only) : copy.deletedMany(rest.length + 1, copy[change.noun]);
};

export const watchDeletions = (undo: Pick<ReturnType<typeof createTodoUndo>, "watch" | "undo">, queue: Pick<ToastQueue, "message" | "toast">, id: string): (() => void) => {
  let close = () => {};

  let count = 0;

  const unwatch = undo.watch(change => {
    close();
    close = () => {};

    if (change.kind === "deleted") {
      const card = `${id}:${count += 1}`;
      const text = line(change);
      close = queue.message({ id: card, body: () => <UndoBody line={text} undo={() => void undo.undo()} close={() => queue.toast.dismiss(card)} />, closed: () => {}, started: true, timed: true });
    }
  });

  return () => {
    unwatch();
    close();
  };
};

export const deletionToasts = <T extends Parameters<typeof watchDeletions>[0]>(undo: T, queue: Parameters<typeof watchDeletions>[1], id: string): T => {
  onCleanup(watchDeletions(undo, queue, id));

  return undo;
};
