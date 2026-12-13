import { hidePopover, showPopover } from "@dnd-kit/dom/utilities";

type Move = (element: HTMLElement, by: { x: number; y: number }, slide: boolean) => void;

export const dropLine = (move: Move, motion: () => { duration: number; easing: string }) => {
  let box: HTMLElement | undefined;
  let bar: HTMLElement | undefined;
  let left = 0;
  let half = 0;
  let on = false;
  let at: number | null = null;
  let opened = 0;
  let fade: Animation | undefined;

  const fadeTo = (to: number) => {
    if (!bar) return;
    const from = Number.parseFloat(getComputedStyle(bar).opacity);
    const { duration, easing } = motion();

    fade?.cancel();
    bar.style.opacity = String(to);

    if (duration > 0 && Math.abs(from - to) > 0.01) fade = bar.animate({ opacity: [from, to] }, { duration, easing });
  };

  const raise = (open: number) => { if (open === opened && box) { hidePopover(box); showPopover(box); } };

  return {
    box: (element: HTMLElement) => { box = element; },
    bar: (element: HTMLElement) => { bar = element; },
    open: (row: DOMRect) => {
      if (!box || !bar) return;
      const open = ++opened;

      left = row.left;
      on = false;
      at = null;
      fade?.cancel();
      bar.style.opacity = "0";
      Object.assign(box.style, { left: `${row.left}px`, width: `${row.width}px` });
      raise(open);
      half = box.offsetHeight / 2;
      requestAnimationFrame(() => raise(open));
    },
    ride: (top: number) => {
      if (box) box.style.translate = `0 ${top - half}px`;
    },
    place: (x: number | null, shows: string) => {
      if (!box || !bar) return;
      box.dataset.shows = shows;

      if (x === null) {
        if (on) { on = false; fadeTo(0); }

        return;
      }

      if (x !== at) move(bar, { x: x - left, y: 0 }, on);
      at = x;

      if (!on) { on = true; fadeTo(1); }
    },
    steps: (steps: readonly { level: number; down: number; up: number }[]) => {
      const named = steps.map(step => `${step.level}:${step.down.toFixed(1)}:${step.up.toFixed(1)}`).join(" ");

      if (box && box.dataset.steps !== named) box.dataset.steps = named;
    },
    close: () => {
      const shut = box, open = opened;

      if (!shut) return;
      on = false;
      fadeTo(0);
      setTimeout(() => { if (open === opened) hidePopover(shut); }, motion().duration);
    },
    remove: () => {
      opened++;

      if (box) hidePopover(box);
    },
  };
};
