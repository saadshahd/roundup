import { createResizeObserver } from "@solid-primitives/resize-observer";
import { createMemo, createSignal } from "solid-js";

const context = typeof document === "undefined" ? null : document.createElement("canvas").getContext("2d");

const widthOf = (text: string, face: HTMLElement): number => {
  if (!context) return 0;
  context.font = getComputedStyle(face).font;

  return context.measureText(text).width;
};

export const createFitName = (names: () => readonly string[]) => {
  const [box, setBox] = createSignal<HTMLElement>();
  const [face, setFace] = createSignal<HTMLElement>();
  const [width, setWidth] = createSignal(0);
  const measure = () => setWidth(box()?.clientWidth ?? 0);

  if (typeof ResizeObserver !== "undefined") createResizeObserver(() => box() ?? [], measure);

  const text = createMemo(() => {
    const el = face();
    const longest = [...names()].sort((a, b) => b.length - a.length);

    if (!el || !box() || width() === 0) return longest[0] ?? "";

    return longest.find(name => widthOf(name, el) <= width()) ?? longest.at(-1) ?? "";
  });

  return { ref: (el: HTMLElement) => { setBox(el); measure(); }, faceRef: setFace, text };
};
