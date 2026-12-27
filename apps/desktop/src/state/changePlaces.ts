import type { Place } from "../changes/lines";

export type Remembered = { open: string | undefined; places: Map<string, Place> };

export const createChangePlaces = () => {
  const remembered = new Map<string, Remembered>();

  return {
    of: (id: string): Remembered => {
      const found = remembered.get(id);

      if (found) return found;
      const made: Remembered = { open: undefined, places: new Map() };

      remembered.set(id, made);

      return made;
    },
  };
};
