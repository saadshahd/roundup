import type { SurfaceRect } from "./nativeProtocol";

const openBubbleRects = new Map<string, SurfaceRect>();

const focusedBubbleIds = new Set<string>();

let cutoutStack: HTMLElement | null = null;

let cutoutArea: HTMLElement | null = null;

const clearCutoutAttributes = (stack: HTMLElement): void => {
  stack.removeAttribute("data-gpu-bubble-cutout");
  stack.removeAttribute("data-gpu-bubble-focused");
  stack.style.removeProperty("--gpu-bubble-cutout");
};

const syncBubbleCutout = (): void => {
  const stack = cutoutStack;

  if (!stack || !stack.isConnected) return;

  if (openBubbleRects.size === 0) {
    clearCutoutAttributes(stack);

    return;
  }

  const area = cutoutArea && cutoutArea.isConnected ? cutoutArea : stack;
  const base = area.getBoundingClientRect();
  const holes: string[] = [];

  for (const rect of openBubbleRects.values()) {
    const left = Math.max(0, Math.round(rect.x - base.x));
    const top = Math.max(0, Math.round(rect.y - base.y));
    const right = Math.max(left, Math.round(rect.x + rect.width - base.x));
    const bottom = Math.max(top, Math.round(rect.y + rect.height - base.y));

    if (right > left && bottom > top) {
      const point = (x: number, y: number) => `${x}px ${y}px`;

      holes.push([point(left, top), point(right, top), point(right, bottom), point(left, bottom), point(left, top), "0 0"].join(", "));
    }
  }

  if (holes.length === 0) {
    clearCutoutAttributes(stack);

    return;
  }

  stack.dataset.gpuBubbleCutout = "true";
  stack.style.setProperty("--gpu-bubble-cutout", `polygon(evenodd, 0 0, 100% 0, 100% 100%, 0 100%, 0 0, ${holes.join(", ")})`);

  const focused = [...focusedBubbleIds].some((id) => openBubbleRects.has(id));

  if (focused) stack.dataset.gpuBubbleFocused = "true";
  else stack.removeAttribute("data-gpu-bubble-focused");
};

export const registerBubbleCutoutStack = (stack: HTMLElement | null, area: HTMLElement | null = null): void => {
  if (cutoutStack && cutoutStack !== stack) clearCutoutAttributes(cutoutStack);

  cutoutStack = stack;
  cutoutArea = area;
  syncBubbleCutout();
};

export const setBubbleCutoutRect = (id: string, rect: SurfaceRect): void => {
  openBubbleRects.set(id, rect);
  syncBubbleCutout();
};

export const setBubbleCutoutFocused = (id: string, focused: boolean): void => {
  if (focused) {
    if (focusedBubbleIds.has(id)) return;
    focusedBubbleIds.add(id);
  } else if (!focusedBubbleIds.delete(id)) return;

  syncBubbleCutout();
};

export const clearBubbleCutout = (id: string): void => {
  const hadRect = openBubbleRects.delete(id);
  const hadFocus = focusedBubbleIds.delete(id);

  if (hadRect || hadFocus) syncBubbleCutout();
};

export const renameBubbleCutout = (from: string, to: string): void => {
  const rect = openBubbleRects.get(from);

  if (rect) {
    openBubbleRects.delete(from);
    openBubbleRects.set(to, rect);
  }

  if (focusedBubbleIds.delete(from)) focusedBubbleIds.add(to);
};
