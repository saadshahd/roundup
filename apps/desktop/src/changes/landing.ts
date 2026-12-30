import { createEffect, createMemo, untrack } from "solid-js";

type Landing = {
  signature: () => string;
  rows: () => readonly string[];
  picked: () => string | undefined;
  setPicked: (key: string) => void;
};

export const createLanding = (input: Landing) => {
  const landed = createMemo(() => {
    input.signature();

    return untrack(() => input.rows()[0]);
  });

  createEffect(() => ({ chosen: input.picked(), landing: landed() }), ({ chosen, landing }) => { if (chosen === undefined && landing !== undefined) input.setPicked(landing); });

  return () => {
    const chosen = input.picked();

    return chosen !== undefined && input.rows().includes(chosen) ? chosen : landed();
  };
};
