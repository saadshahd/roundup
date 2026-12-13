import { createEffect, createSignal } from "solid-js";
import { debounce } from "@solid-primitives/scheduled";

export const createLate = <Key>(pending: () => Key | false | undefined) => {
  const [late, setLate] = createSignal(false);
  const raise = debounce(() => setLate(true), 150);

  createEffect(pending, waiting => {
    raise.clear();
    setLate(false);

    if (waiting) raise();
  });

  return late;
};
