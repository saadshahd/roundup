import { onCleanup } from "solid-js";
import type { createTodoUndo, HistoryChange } from "../state/undo";
import { MessageBody } from "../ink/messageToast";
import { copy } from "./copy";
import type { ToastQueue } from "./queue";
import { UndoBody } from "./UndoBody";

type Deleted = Extract<HistoryChange, { kind: "deleted" }>;

const line = (change: Deleted) => {
  const [only, ...rest] = change.names;

  if (change.noun === "agents") {
    const gone = only && !rest.length ? copy.clearedOne(only) : copy.clearedMany(change.names.length);

    return change.kept ? copy.clearedKept(gone, change.kept) : gone;
  }

  return only && !rest.length ? copy.deletedOne(only) : copy.deletedMany(rest.length + 1, copy[change.noun]);
};

export const watchDeletions = (undo: Pick<ReturnType<typeof createTodoUndo>, "watch" | "undo" | "failure">, queue: Pick<ToastQueue, "message">, id: string): (() => void) => {
  let close = () => {};

  let count = 0;

  const restore = async (card: string) => {
    await undo.undo();
    const failure = undo.failure();

    if (failure) queue.message({ id: `${card}:failed`, body: () => <MessageBody message={failure} />, closed: () => {}, started: true });
  };

  const unwatch = undo.watch(change => {
    close();
    close = () => {};

    if (change.kind === "deleted") {
      const card = `${id}:${count += 1}`;
      const text = line(change);
      close = queue.message({ id: card, body: () => <UndoBody line={text} undo={() => void restore(card)} />, closed: () => {}, started: true, timed: true });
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
