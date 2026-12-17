import type { Size } from "./emulator";
import type { RectState } from "./nativeProtocol";

export const DEFAULT_SIZE: Size = { cols: 80, rows: 24 };

export const ENGINE_PADDING_X_CSS = 12;

export const ENGINE_PADDING_Y_CSS = 6;

export const PANE_TOP_INSET_FALLBACK_CSS = 32;

export const FIT_SETTLE_MS = 60;

export const moveButton = (buttons: number): number =>
  (buttons & 1) ? 0 : (buttons & 2) ? 2 : (buttons & 4) ? 1 : -1;

export const mouseMods = (event: PointerEvent | WheelEvent) => ({
  shift: event.shiftKey,
  control: event.ctrlKey,
  option: event.altKey,
  command: event.metaKey,
});

export const surfacePoint = (surface: HTMLElement, event: PointerEvent | WheelEvent) => {
  const box = surface.getBoundingClientRect();

  return { x: event.clientX - box.left, y: event.clientY - box.top };
};

export const hostInsets = (prepared: HTMLElement) => {
  const style = getComputedStyle(prepared);
  const padX = (Number.parseFloat(style.paddingLeft) || 0) + (Number.parseFloat(style.paddingRight) || 0);
  let padY = (Number.parseFloat(style.paddingTop) || 0) + (Number.parseFloat(style.paddingBottom) || 0);

  if (prepared.matches(".pane-screen")) {
    const existingHost = prepared.querySelector<HTMLElement>(".gpu-terminal-host");
    const hostTop = existingHost ? Number.parseFloat(getComputedStyle(existingHost).paddingTop) : Number.NaN;
    const overHeight = prepared.parentElement?.querySelector<HTMLElement>(".pane-over")?.getBoundingClientRect().height ?? 0;

    if (Number.isFinite(hostTop) && hostTop > 0) padY += hostTop;
    else if (overHeight > 0) padY += overHeight;
    else padY += PANE_TOP_INSET_FALLBACK_CSS;
  }

  return { x: padX + ENGINE_PADDING_X_CSS, y: padY + ENGINE_PADDING_Y_CSS };
};

export const isElementHidden = (element: HTMLElement): boolean => {
  if (!element.isConnected || element.closest("[hidden], [inert]")) return true;

  if (element.closest(".window[data-main-area]")) return true;

  const style = getComputedStyle(element);

  return style.display === "none" || style.visibility === "hidden";
};

export const isCoveredByChrome = (host: HTMLElement): boolean => {
  if (host.dataset.gpuCovered === "true") return true;

  const pane = host.closest(".pane");

  if (pane?.querySelector(".changes-view:not([hidden])")) return true;

  const body = host.closest(".pane-body");

  if (body?.querySelector(".map-view, .project-map, .empty-state, .pane-door, .pane-group")) return true;

  return false;
};

export const sameRectState = (a: RectState | null, b: RectState): boolean =>
  a !== null
  && a.rect.x === b.rect.x
  && a.rect.y === b.rect.y
  && a.rect.width === b.rect.width
  && a.rect.height === b.rect.height
  && a.dpr === b.dpr
  && a.visible === b.visible;
