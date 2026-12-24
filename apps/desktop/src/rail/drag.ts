import { createEffect, createSignal } from "solid-js";
import { makeEventListener } from "@solid-primitives/event-listener";
import type { ConnectedProject } from "../state/connectedProject";
import { ROW } from "./rows";

export const createRailDrag = (rail: ConnectedProject["rail"], container: () => HTMLElement | undefined, docks: () => readonly HTMLElement[], openRow: (id: string) => void) => {
  const [railStep, setRailStep] = createSignal(1);

  let pointerAt: { x: number; y: number } | null = null;

  let released: boolean | null = null;

  const outside = (point: { x: number; y: number }) => {
    const boxes = [container(), ...docks()].flatMap(region => region ? [region.getBoundingClientRect()] : []);

    return boxes.length > 0 && boxes.every(box => point.x < box.left || point.x >= box.right || point.y < box.top || point.y >= box.bottom);
  };

  const pointerOutside = () => released ?? (pointerAt !== null && outside(pointerAt));

  createEffect(() => [container(), ...docks()].filter((region): region is HTMLElement => region !== undefined), regions => {
    const tree = regions[0];

    if (!tree) return;

    if (tree) {
      const probe = tree.appendChild(document.createElement("span"));
      probe.style.display = "inline-block";
      probe.style.width = "var(--rail-step)";
      const width = probe.getBoundingClientRect().width;
      probe.remove();

      if (width > 0) setRailStep(width);
    }

    const press = (event: PointerEvent) => {
      released = null;
      pointerAt = { x: event.clientX, y: event.clientY };
    };

    const release = (event: PointerEvent) => { released = outside({ x: event.clientX, y: event.clientY }); };

    const clear = () => { released = null; };

    const follow = (event: PointerEvent) => { pointerAt = { x: event.clientX, y: event.clientY }; };

    const enter = (key: KeyboardEvent) => {
      if (key.key !== "Enter" || key.metaKey || key.ctrlKey || key.altKey || key.shiftKey || !(key.target instanceof HTMLElement) || !key.target.matches(ROW)) return;

      const id = key.target.closest<HTMLElement>("[data-id]")?.dataset.id;

      if (id === undefined || !rail.nodes.some(node => node.id === id)) return;
      key.stopPropagation();
      key.preventDefault();
      openRow(id);
    };

    const stops = [
      makeEventListener(window, "pointerdown", press, { capture: true }),
      makeEventListener(window, "pointermove", follow, { capture: true }),
      makeEventListener(window, "pointerup", release, { capture: true }),
      makeEventListener(window, "keydown", clear, { capture: true }),
      ...regions.map(region => makeEventListener(region, "keydown", enter, { capture: true })),
    ];

    return () => stops.forEach(stop => stop());
  });

  return { railStep, pointerOutside };
};
