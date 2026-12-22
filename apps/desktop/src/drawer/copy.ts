import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  tryAgain: sharedCopy.retryStorage,
  close: sharedCopy.close,
  drawer: sharedCopy.drawer,
  maximise: sharedCopy.maximise,
  restore: sharedCopy.restore,
  youAsked: "You asked",
  whereItIs: "Where it is",
  done: (count: number) => `${count} done`,
} as const;
