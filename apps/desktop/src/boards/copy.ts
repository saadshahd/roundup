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
  send: sharedCopy.send,
  /** @prose */
  noAgent: "No Agent in this Workstream is available.",
  questionLabel: "Your question",
  requestLabel: "Your request",
  noMatch: sharedCopy.noMatch,
  agentLabel: "Choose Agent",
  selectionLabel: "Selection",
  /** @prose */
  noReply: (name: string) => `No reply from ${name} yet, so the selection stays.`,
  polishRefused: (name: string) => `${name} did not change the selection.`,
  working: "Working…",
  promptBody: (home: string, revision: number, ids: string, scene: string, svg: string) =>
    [`Board home: ${home}`, `Revision: ${revision}`, `Element ids: ${ids}`, `Scene JSON: ${scene}`, `SVG: ${svg}`].join("\n"),
  askInstruction: (home: string) => `Answer by element id. Name the ids you mean. Use board.presence { home: "${home}", holding: [<ids>], acting: "answering" }.`,
  polishRequest: "Redraw the selection clean.",
  polishInstruction: (home: string, revision: number, ids: string) => `Hold board.presence { home: "${home}", holding: [${ids}], acting: "polishing" } while you work. Clear it with holding: [] and acting: null when you finish. Clear it too when an edit is refused. Use board.edit with expectedRevision ${revision}. Add the clean shapes and delete the selected ones in one edit.`,
  drawBody: (home: string, revision: number, scene: string) => [`Board home: ${home}`, `Revision: ${revision}`, `Scene JSON: ${scene}`].join("\n"),
  drawInstruction: (revision: number) => `Draw through board.edit with expectedRevision ${revision}. Put a library shape down with place. Call board.library to list them. Never move or delete an element you do not own.`,
  absent: (count: number) => `${count} ${count === 1 ? sharedCopy.agents.slice(0, -1) : sharedCopy.agents}`,
  loadFailed: "Board canvas could not load.",
};
