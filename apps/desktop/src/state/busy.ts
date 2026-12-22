import { makeEventListener } from "@solid-primitives/event-listener";
import { isTextEntry } from "../keys/focus";

export const BUSY_MS = 3000;

const CENTRE = ".centre-frame, .drawer";

const inCentre = (element: Element | null): boolean => element?.closest(CENTRE) != null;

export const createBusy = (now: () => number = Date.now): (() => boolean) => {
  let last = Number.NEGATIVE_INFINITY;

  const stamp = (event: Event) => {
    if (event.target instanceof Element && inCentre(event.target)) last = now();
  };

  for (const name of ["keydown", "wheel", "scroll"]) makeEventListener(document, name, stamp, { capture: true, passive: true });

  return () => {
    const focus = document.activeElement;

    return (isTextEntry(focus) && inCentre(focus)) || now() - last < BUSY_MS;
  };
};
