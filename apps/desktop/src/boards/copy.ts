import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  board: "Board",
  you: sharedCopy.you,
  refusedLocked: (by: string) => `Edit refused — kept-locked by ${by}.`,
  keptLocked: (count: number) => `You kept-locked ${count} ${count === 1 ? "drawing" : "drawings"}.`,
  releasedLock: "The lock is off.",
  editFailed: "Your last change is not saved. The board lost its connection.",
  askAbout: "Ask about this",
  polish: "Polish",
  drawWith: "Draw with…",
  undo: "Undo polish",
  send: "Send it",
  noAgent: "This Workstream has no Agent.",
  questionLabel: "Your question",
  requestLabel: "Your request",
  agentLabel: "Choose Agent",
  selectionLabel: "Selection",
  noReply: (name: string) => `${name} did not reply.`,
  polishRefused: (name: string) => `${name} did not change the selection.`,
  loadFailed: "Board canvas could not load.",
};
