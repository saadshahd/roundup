export const followPlace = (element: HTMLElement, moved: () => void): (() => void) => {
  let stop: (() => void) | undefined;
  let stopped = false;

  void import("@floating-ui/dom").then(({ autoUpdate }) => {
    if (!stopped) stop = autoUpdate(element, element, moved, { elementResize: false });
  });

  return () => {
    stopped = true;
    stop?.();
  };
};
