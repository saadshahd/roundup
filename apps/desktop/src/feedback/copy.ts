import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  title: "Send feedback",
  line: "What happened?",
  noGh: "gh is not installed, so Send opens GitHub in your browser.",
  signedOut:
    "gh is signed out, so Send opens GitHub in your browser. Run gh auth login to send from here.",
  noDaemon: "Not connected, so Send opens GitHub in your browser.",
  checking: "Checking gh…",
  /** @prose */
  needsText: "Write what happened first.",
  noCommit: "no commit",
  unknown: "unknown",
  engineModelHeading: "Engine & model",
  callEngineModel: (agent: string, who: string) => `- Call (${agent}): ${who}`,
  noteEngineModel: (agent: string, who: string) => `- Note (${agent}): ${who}`,
  send: sharedCopy.send,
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
} as const;
