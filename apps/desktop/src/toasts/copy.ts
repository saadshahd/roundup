import { copy as sharedCopy, type CopyValue } from "../sharedCopy";

export const copy = {
  close: sharedCopy.close,
  needsYou: sharedCopy.needsYou,
  toastLine: (value1: CopyValue, value2: CopyValue) => `${value1}: ${value2}`,
  toastsRegion: sharedCopy.updates,
  noticesMore: sharedCopy.plus,
  noticesMoreLabel: (value1: CopyValue) => `Show ${value1} more`,
  toastOverflow: (value1: CopyValue) => `And ${value1} more`,
  undo: sharedCopy.todoUndo,
  todos: sharedCopy.todos,
  pads: sharedCopy.pads,
  deletedOne: (value1: CopyValue) => `Deleted "${value1}"`,
  deletedMany: (value1: CopyValue, value2: CopyValue) => `Deleted ${value1} ${value2}`,
  cleared: (count: CopyValue) => `Cleared ${count}`,
  clearedKept: (count: CopyValue, kept: CopyValue) => `Cleared ${count} · ${kept}`,
  changedTodo: sharedCopy.changedTodo,
  updateName: sharedCopy.updateName,
  roundup: sharedCopy.roundup,
  herdrCore: sharedCopy.herdrCore,
  updateReady: "is ready",
  /** @prose */
  unstartedLog: "Message of work the user did not start",
} as const;
