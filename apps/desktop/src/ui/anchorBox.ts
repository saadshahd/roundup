export const anchorBox = (element: HTMLElement | null | undefined, replacement?: () => HTMLElement | null | undefined): DOMRect | null => {
  const live = (candidate: HTMLElement | null | undefined) => candidate?.checkVisibility() ? candidate : null;

  return (live(element) ?? live(replacement?.()))?.getBoundingClientRect() ?? null;
};
