import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  board: sharedCopy.board,
  you: sharedCopy.you,
  refusedLocked: (by: string) => `Edit refused — kept-locked by ${by}.`,
  keptLocked: (count: number) => `You kept-locked ${count} ${count === 1 ? "drawing" : "drawings"}.`,
  releasedLock: "The lock is off.",
  editFailed: "Your last change is not saved. The board lost its connection.",
  absent: (count: number) => `${count} ${count === 1 ? sharedCopy.agents.slice(0, -1) : sharedCopy.agents}`,
  loadFailed: "Board canvas could not load.",
};
