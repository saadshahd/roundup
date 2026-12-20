import { autoUpdate } from "@floating-ui/dom";

export const followPlace = (element: HTMLElement, moved: () => void): (() => void) => autoUpdate(element, element, moved, { elementResize: false });
