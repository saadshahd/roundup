import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  tryAgain: sharedCopy.retryStorage,
  close: sharedCopy.close,
  drawer: sharedCopy.drawer,
  maximise: sharedCopy.maximise,
  restore: sharedCopy.restore,
} as const;
