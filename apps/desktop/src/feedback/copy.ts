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
  back: "Reports",
  open: "Open",
  merge: "Merge",
  drop: "Drop",
  dropping: "Dropping…",
  undo: "Undo",
  undoing: "Undoing…",
  merging: "Merging…",
  dropped: "Report dropped",
  calls: (count: number) => `${count} ${count === 1 ? "call" : "calls"}`,
  notes: (count: number) => `${count} ${count === 1 ? "note" : "notes"}`,
  callsHead: "Calls",
  notesHead: "Notes",
  reportText: "What happened?",
  noDrafts: "No reports drafted.",
  loadFailed: "Reports could not load.",
  time: (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }),
  chose: (first: string) => `Choose ${first}`,
} as const;
