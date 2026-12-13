import { onCleanup } from "solid-js";

export const RETRY_AFTER_MS = [5_000, 30_000] as const;

export const createRetries = (ask: () => void) => {
  let tried = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const stop = () => { clearTimeout(timer); timer = undefined; };

  onCleanup(stop);

  return {
    fresh: () => { stop(); tried = 0; },
    failed: () => {
      stop();
      const after = RETRY_AFTER_MS[tried];

      if (after === undefined) return;
      tried += 1;
      timer = setTimeout(ask, after);
    },
  };
};
