import { copy } from "./copy";
import type { ExitState } from "../state/rail";

export const exitText = (exit: ExitState): string => {
  switch (exit.kind) {
    case "code":
      return copy.exitedCode(exit.code);
    case "signal":
      return copy.exitedBySignal;
    case "unknown":
      return copy.exited;
  }
};
