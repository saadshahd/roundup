import { createResizeObserver } from "@solid-primitives/resize-observer";
import { createEffect, createSignal } from "solid-js";

export const createCutTitle = (text: () => string, options: { track?: () => void; watch?: (box: HTMLElement) => Element | null } = {}) => {
  const [box, setBox] = createSignal<HTMLElement>();
  const [cut, setCut] = createSignal(false);

  const measure = () => {
    const el = box();

    setCut(!!el && (el.scrollWidth > el.clientWidth || el.scrollHeight > el.clientHeight));
  };

  createEffect(() => {
    text();
    options.track?.();
    box();
  }, () => {
    queueMicrotask(measure);
  });

  if (typeof ResizeObserver !== "undefined") createResizeObserver(() => {
    const el = box();

    return el ? [el, options.watch?.(el)] : [];
  }, measure);

  const title = () => (cut() ? text() : undefined);

  return { ref: setBox, title, attrs: () => ({ ref: setBox, title: title() }) };
};
