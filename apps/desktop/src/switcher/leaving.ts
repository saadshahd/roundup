import { createSignal, flush, untrack } from "solid-js";

const CLEAR_UP_MS = 100;

export const createLeaving = (finish: () => void) => {
  const [leaving, setLeaving] = createSignal(false);

  const end = (): void => { if (untrack(leaving)) finish(); };

  return {
    leaving,
    end,
    begin: (): void => {
      setLeaving(true);
      setTimeout(end, CLEAR_UP_MS);
      flush();
    },
    stop: (): void => void setLeaving(false),
  };
};

export const moveFocus = (from: HTMLElement | undefined, to: HTMLElement | null): void => {
  if (to) to.focus({ preventScroll: true });
  else from?.blur();
};
