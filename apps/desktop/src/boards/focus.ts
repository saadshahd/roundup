import { createEffect, onCleanup } from "solid-js";
import { captureFocus, returnFocus } from "../keys/focus";
import type { SurfaceMount } from "./surface";

type BoardFocus = {
  surface(): SurfaceMount | undefined;
  centre(): HTMLElement | null | undefined;
  editorClosed(): boolean;
};

export const createBoardFocus = (deps: BoardFocus) => {
  const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const placed = captureFocus(true);
  const arrived = captureFocus();

  queueMicrotask(() => placed(() => deps.centre()?.focus({ preventScroll: true })));

  onCleanup(() => {
    const active = document.activeElement;

    if (!active || active === document.body || deps.centre()?.contains(active)) returnFocus(opener);
  });

  const refocus = () => {
    const mine = deps.surface();

    requestAnimationFrame(() => {
      const active = document.activeElement;

      if (mine && deps.surface() === mine && (!active || active === document.body)) mine.focus();
    });
  };

  createEffect(deps.editorClosed, (closed, previous) => {
    if (closed && previous === false) queueMicrotask(refocus);
  });

  return { refocus, ready: () => arrived(() => deps.surface()?.focus()) };
};
