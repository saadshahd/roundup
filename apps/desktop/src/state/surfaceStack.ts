import { createEventListener } from "@solid-primitives/event-listener";
import { createEffect, createSignal } from "solid-js";

export type SurfaceId = "centre" | "board" | "pad" | "drawer";

const ABOVE_SHELF = 1;

const [order, setOrder] = createSignal<readonly SurfaceId[]>([]);

export const activateSurface = (id: SurfaceId) => setOrder(list => list.at(-1) === id ? list : [...list.filter(each => each !== id), id]);

export const releaseSurface = (id: SurfaceId) => setOrder(list => list.includes(id) ? list.filter(each => each !== id) : list);

export const surfaceRank = (id: SurfaceId) => order().indexOf(id) + 1;

export const topSurface = () => order().at(-1);

export const bindSurface = ({ id, element, open }: { id: SurfaceId; element: () => HTMLElement | undefined; open?: (() => boolean) | undefined }) => {
  if (open) createEffect(open, isOpen => {
    if (!isOpen) return undefined;
    activateSurface(id);

    return () => releaseSurface(id);
  });

  createEffect(() => [element(), surfaceRank(id)] as const, ([target, rank]) => {
    if (!target) return;

    if (rank > 0) target.style.zIndex = String(rank + ABOVE_SHELF);
    else target.style.zIndex = "";
  });

  const activate = () => activateSurface(id);

  createEventListener(element, "pointerdown", activate, true);
  createEventListener(element, "focusin", activate);
};
