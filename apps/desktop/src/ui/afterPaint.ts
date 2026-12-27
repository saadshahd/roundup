const HIDDEN_WINDOW_MS = 100;

export const afterPaint = (run: () => void): void => {
  let ran = false;

  const once = () => {
    if (ran) return;
    ran = true;
    clearTimeout(fallback);
    run();
  };

  const fallback = setTimeout(once, HIDDEN_WINDOW_MS);

  requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(once)));
};
