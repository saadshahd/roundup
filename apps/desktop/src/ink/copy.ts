import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  details: sharedCopy.details,
  retrying: sharedCopy.retrying,
  failed: sharedCopy.failed,
  error: sharedCopy.error,
  retry: sharedCopy.retry,
  dismissFailure: sharedCopy.dismissFailure,
  report: sharedCopy.report,
  dismissedFailure: sharedCopy.dismissedFailure,
  needsYouGlyph: sharedCopy.needsYouGlyph,
  blocked: sharedCopy.blocked,
  working: sharedCopy.working,
  idle: sharedCopy.idle,
  done: sharedCopy.done,
  exitedBySignal: sharedCopy.exitedBySignal,
  openItem: sharedCopy.openEvidence,
  exited: "exited",
  exitedCode: (code: number) => `exited ${code}`,
} as const;
