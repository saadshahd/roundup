import { createEffect, createMemo, untrack } from "solid-js";
import { moduleKey } from "./ChangedTree";
import { OVERVIEW } from "./lens";

type Landing = {
  signature: () => string;
  rows: () => readonly string[];
  modules: () => readonly { name: string }[];
  picked: () => string | undefined;
  setPicked: (key: string) => void;
};

export const createLanding = (input: Landing) => {
  const landed = createMemo(() => {
    input.signature();

    return untrack(() => {
      if (input.rows().length === 0) return undefined;

      const keys = input.modules().map(module => moduleKey(module.name));

      return keys[0] ?? OVERVIEW;
    });
  });

  createEffect(() => ({ chosen: input.picked(), landing: landed() }), ({ chosen, landing }) => { if (chosen === undefined && landing !== undefined && landing !== OVERVIEW) input.setPicked(landing); });

  return () => {
    const chosen = input.picked();
    const listed = chosen === OVERVIEW ? input.rows().length > 0 : chosen !== undefined && input.rows().includes(chosen);

    return listed ? chosen : landed();
  };
};
