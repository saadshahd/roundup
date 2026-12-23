import type { Lens } from "../changes/lens";
import type { Place } from "../changes/lines";

export type Remembered = { open: string | undefined; lens: Lens; places: Map<string, Place> };

export const createChangePlaces = () => {
  const remembered = new Map<string, Remembered>();

  return {
    of: (id: string): Remembered => {
      const found = remembered.get(id);

      if (found) return found;
      const made: Remembered = { open: undefined, lens: "modules", places: new Map() };

      remembered.set(id, made);

      return made;
    },
  };
};
