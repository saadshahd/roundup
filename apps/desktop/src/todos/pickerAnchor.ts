import { untrack } from "solid-js";
import { anchorBox } from "../ui/anchorBox";

export const pickerAnchor = (source: { target: () => { anchor: HTMLElement } | null; replacement?: (() => HTMLElement | null | undefined) | undefined }) => ({
  getBoundingClientRect: () => untrack(() => anchorBox(source.target()?.anchor, source.replacement) ?? source.target()?.anchor.getBoundingClientRect() ?? new DOMRect()),
});
