import { copy as shelfCopy } from "../shelf/copy";
import { copy as sharedCopy } from "../sharedCopy";

const calls = (count: number) => `${count} ${count === 1 ? "call" : "calls"}`;

const clockTime = (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });

export const copy = {
  reports: sharedCopy.reports,
  send: sharedCopy.send,
  sending: sharedCopy.sending,
  back: "All reports",
  open: sharedCopy.openDraft,
  drop: sharedCopy.drop,
  undo: sharedCopy.todoUndo,
  undoing: "Undoing…",
  reportText: "Describe the report",
  merge: "Merge",
  dropping: "Dropping…",
  merging: "Merging…",
  bar: "Report selection",
  clear: shelfCopy.clear,
  selected: (count: number) => `${count} selected`,
  dropN: (count: number) => `${sharedCopy.drop} ${count}`,
  droppedN: (count: number) => count === 1 ? "1 report dropped" : `${count} reports dropped`,
  notes: sharedCopy.noteCount,
  callsHead: "Calls",
  notesHead: "Notes from Agents",
  noDrafts: "No reports drafted.",
  calls,
  dotted: sharedCopy.dotted,
  stamp: (at: number, agent: string, engine?: string, model?: string) =>
    sharedCopy.draftIdentity(clockTime(at), agent, ...[engine, model].filter((part): part is string => Boolean(part))),
} as const;
