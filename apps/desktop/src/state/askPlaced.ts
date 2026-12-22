import type { Ask } from "@contracts/ask/Ask";
import type { AskPart } from "@contracts/ask/AskPart";

export const createPlacedWatch = <Entry>(entryOf: (ask: Ask) => Entry) => {
  const states = new Map<string, readonly AskPart["state"][]>();
  const listeners = new Set<(end: { entry: Entry; index: number }) => void>();

  return {
    watch: (ask: Ask): void => {
      const before = states.get(ask.id);

      states.set(ask.id, ask.parts.map(part => part.state));

      ask.parts.forEach((part, index) => {
        if (before?.[index] !== "placing" || part.state === "placing" || part.state === "dropped") return;

        for (const listener of listeners) listener({ entry: entryOf(ask), index });
      });
    },
    listen: (listener: (end: { entry: Entry; index: number }) => void): (() => void) => {
      listeners.add(listener);

      return () => void listeners.delete(listener);
    },
  };
};
