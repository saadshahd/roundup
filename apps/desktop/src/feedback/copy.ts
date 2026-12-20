import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  title: "Send feedback",
  line: "What happened?",
  noGh: "gh is not installed, so Send opens GitHub in your browser.",
  signedOut:
    "gh is signed out, so Send opens GitHub in your browser. Run gh auth login to send from here.",
  checking: "Checking gh…",
  /** @prose */
  needsText: "Write what happened first.",
  noCommit: "no commit",
  unknown: "unknown",
  send: "Send",
  sending: sharedCopy.sending,
  close: sharedCopy.close,
  /** @prose */
  filed: (number: number) => `Feedback sent as Issue #${number}`,
  /** @prose */
  openIssue: "Select to open it.",
  /** @prose */
  unconfirmed: "Feedback may not have been sent.",
  /** @prose */
  notSent: "Your feedback was not sent.",
  reports: "Reports",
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
  calls: (count: number) => `${count} ${count === 1 ? "call" : "calls"}`,
  notes: sharedCopy.noteCount,
  callsHead: "Calls",
  notesHead: "Notes from Agents",
  noDrafts: "No reports drafted.",
  time: (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }),
} as const;
