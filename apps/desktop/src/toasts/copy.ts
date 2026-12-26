import { copy as sharedCopy, type CopyValue } from "../sharedCopy";

export const copy = {
  needsYou: sharedCopy.needsYou,
  toastLine: (value1: CopyValue, value2: CopyValue) => `${value1}: ${value2}`,
  toastsRegion: sharedCopy.updates,
  noticesMore: sharedCopy.plus,
  noticesMoreTip: sharedCopy.showMore,
  noticesMoreLabel: (value1: CopyValue) => `Show ${value1} more`,
  toastOverflow: (value1: CopyValue) => `And ${value1} more`,
  undo: sharedCopy.todoUndo,
  todos: sharedCopy.todos,
  pads: sharedCopy.pads,
  deletedOne: (value1: CopyValue) => `Deleted "${value1}"`,
  deletedMany: (value1: CopyValue, value2: CopyValue) => `Deleted ${value1} ${value2}`,
  clearedOne: (value1: CopyValue) => `Cleared "${value1}"`,
  clearedMany: (value1: CopyValue) => `Cleared ${value1} Agents`,
  clearedKept: (value1: CopyValue, value2: CopyValue) => `${value1}, kept ${value2}`,
  changedTodo: sharedCopy.changedTodo,
  updateName: sharedCopy.updateName,
  roundup: sharedCopy.roundup,
  herdrCore: sharedCopy.herdrCore,
  updateReady: "is ready",
  /** @prose */
  unstartedLog: "Message of work the user did not start",
} as const;
