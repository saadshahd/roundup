import { copy as sharedCopy } from "../sharedCopy";

const callCount = (count: number) => `${count} ${count === 1 ? "call" : "calls"}`;

const clockTime = (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });

export const copy = {
  reports: "Reports",
  send: "Send",
  sending: sharedCopy.sending,
  back: "All reports",
  open: sharedCopy.openDraft,
  drop: sharedCopy.drop,
  undo: sharedCopy.todoUndo,
  undoing: sharedCopy.undoing,
  reportText: "Describe the report",
  merge: "Merge",
  dropping: "Dropping…",
  merging: "Merging…",
  dropped: "Report dropped",
  notes: sharedCopy.noteCount,
  callsHead: "Calls",
  notesHead: "Notes from Agents",
  noDrafts: "No reports drafted.",
  counts: (calls: number, notes: number) => sharedCopy.dotted(callCount(calls), sharedCopy.noteCount(notes)),
  stamp: (at: number, agent: string) => sharedCopy.dotted(clockTime(at), agent),
} as const;
