import { createEventListener } from "@solid-primitives/event-listener";
import { createEffect, createSignal } from "solid-js";

export type SurfaceId = "settings" | "centre" | "board" | "pad" | "drawer";

export const STACK_BASE = 3;

const [order, setOrder] = createSignal<readonly SurfaceId[]>([], { ownedWrite: true });

export const activateSurface = (id: SurfaceId) => setOrder(list => list.at(-1) === id ? list : [...list.filter(each => each !== id), id]);

export const releaseSurface = (id: SurfaceId) => setOrder(list => list.includes(id) ? list.filter(each => each !== id) : list);

export const surfaceRank = (id: SurfaceId) => order().indexOf(id) + 1;

export const topSurface = () => order().at(-1);

export const bindSurface = ({ id, element, open, hosts = [] }: { id: SurfaceId; element: () => HTMLElement | undefined; open?: (() => boolean) | undefined; hosts?: readonly SurfaceId[] }) => {
  if (open) createEffect(open, isOpen => {
    if (!isOpen) return undefined;
    activateSurface(id);

    return () => releaseSurface(id);
  });

  createEffect(() => [element(), Math.max(surfaceRank(id), ...hosts.map(surfaceRank))] as const, ([target, rank]) => {
    if (!target) return;

    target.dataset.surface = id;

    if (rank > 0) target.style.zIndex = String(STACK_BASE + rank);
    else target.style.zIndex = "";
  });

  const activate = (event: Event) => {
    const inner = event.target instanceof Element ? event.target.closest("[data-surface]") : null;

    if (inner && inner !== element()) return;
    activateSurface(id);
  };

  createEventListener(element, "pointerdown", activate, true);
  createEventListener(element, "focusin", activate);
};
