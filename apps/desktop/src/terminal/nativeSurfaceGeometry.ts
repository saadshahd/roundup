import { copy as appCopy } from "./copy";
import type { Size } from "./emulator";
import type { RectState, SurfaceRect } from "./nativeProtocol";
import { createScrollbar } from "./nativeScrollbar";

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

export const createNativeDom = (id: string, ariaLabel: string) => {
  const element = document.createElement("div");

  element.className = "gpu-terminal-host";
  element.dataset.terminal = id;
  element.dataset.gpuTerminalSurface = "true";

  const surface = document.createElement("div");

  surface.className = "gpu-terminal-surface";

  const sentinel = document.createElement("div");

  sentinel.className = "gpu-terminal-sentinel";
  sentinel.tabIndex = 0;
  sentinel.setAttribute("role", "textbox");
  sentinel.setAttribute("contenteditable", "plaintext-only");
  sentinel.spellcheck = false;
  sentinel.setAttribute("aria-label", ariaLabel);

  const scrollbar = createScrollbar();

  surface.append(sentinel, scrollbar);
  element.append(surface);

  return { element, surface, sentinel, scrollbar };
};

export const isBubbleHost = (host: HTMLElement | null): boolean =>
  host !== null && host.closest(".bubble-body") !== null;

const isHiddenByWindowChrome = (element: HTMLElement): boolean => {
  if (isBubbleHost(element)) return false;

  if (element.closest(".pane-stack")?.querySelector(":scope > .extension-panel")) return true;

  const win = element.closest(".window");

  if (!win) return false;

  const openDrawer = win.querySelector('.drawer[data-open="true"]');

  if (openDrawer) {
    return openDrawer.getAttribute("data-fill") === "true"
      || openDrawer.getAttribute("data-maximised") === "true";
  }

  return win.getAttribute("data-shelf") === "open"
    && win.getAttribute("data-shelf-maximised") === "true";
};

const hasHiddenComputedStyle = (element: HTMLElement): boolean => {
  for (let current: HTMLElement | null = element; current && current !== document.documentElement; current = current.parentElement) {
    const style = getComputedStyle(current);

    if (style.display === "none" || style.visibility === "hidden" || style.contentVisibility === "hidden") return true;
  }

  return false;
};

export const isElementHidden = (element: HTMLElement): boolean => {
  if (!element.isConnected || element.closest("[hidden], [inert], [data-inactive]")) return true;

  if (element.closest(".window[data-main-area]")) return true;

  return isHiddenByWindowChrome(element) || hasHiddenComputedStyle(element);
};

export const isCoveredByChrome = (host: HTMLElement): boolean => {
  if (host.dataset.gpuCovered === "true") return true;

  const pane = host.closest(".pane");

  if (pane?.querySelector(".changes-view:not([hidden])")) return true;

  const body = host.closest(".pane-body");

  if (body?.querySelector(".map-view, .project-map, .empty-state, .pane-door, .pane-group")) return true;

  return false;
};

const ANCESTOR_ATTRS = [
  "hidden",
  "inert",
  "style",
  "class",
  "data-inactive",
  "data-main-area",
  "data-rail",
  "data-shelf",
  "data-shelf-maximised",
  "data-shelf-mode",
  "data-shelf-reserved",
  "data-shelf-shown",
];

const OVERLAY_ATTRS = ["data-open", "data-maximised", "data-fill", "hidden"];

export const observeSurfaceLayout = (
  host: HTMLElement,
  surface: HTMLElement,
  onChange: (immediateHide: boolean) => void,
): (() => void) => {
  const cleanups: (() => void)[] = [];

  if (typeof ResizeObserver !== "undefined") {
    const resizeObserver = new ResizeObserver(() => onChange(false));

    resizeObserver.observe(host);
    resizeObserver.observe(surface);
    cleanups.push(() => resizeObserver.disconnect());
  }

  if (typeof MutationObserver === "undefined") {
    return () => { for (const stop of cleanups) stop(); };
  }

  const watch = (target: Element, options: MutationObserverInit, immediateHide: boolean) => {
    const observer = new MutationObserver(() => onChange(immediateHide));

    observer.observe(target, options);
    cleanups.push(() => observer.disconnect());
  };

  watch(host, {
    attributes: true,
    attributeFilter: ["hidden", "inert", "style", "class", "data-gpu-covered"],
  }, true);

  const pane = host.closest(".pane") ?? host.parentElement;

  if (pane) {
    watch(pane, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["hidden", "inert", "style", "class", "data-main-area"],
    }, true);
  }

  const paneStack = host.closest(".pane-stack");

  if (paneStack) watch(paneStack, { childList: true }, true);

  const ancestorObserver = new MutationObserver(() => onChange(true));
  let observedAncestor = false;
  const stopAt = host.closest(".window");

  for (let current = host.parentElement; current && current !== document.body && current !== document.documentElement; current = current.parentElement) {
    ancestorObserver.observe(current, { attributes: true, attributeFilter: ANCESTOR_ATTRS });
    observedAncestor = true;

    if (current === stopAt) break;
  }

  if (observedAncestor) cleanups.push(() => ancestorObserver.disconnect());
  else ancestorObserver.disconnect();

  const overlay = stopAt?.querySelector(":scope > .overlay");

  if (overlay) {
    watch(overlay, { childList: true, subtree: true, attributes: true, attributeFilter: OVERLAY_ATTRS }, true);
  }

  return () => { for (const stop of cleanups) stop(); };
};

export const prepareNativeHost = async (
  ready: Promise<void>,
  prepared: HTMLElement,
  cellSize: () => { width: number; height: number },
  isDisposed: () => boolean,
  settled = () => true,
  signal?: AbortSignal,
): Promise<Size> => {
  signal?.throwIfAborted();
  await ready;
  signal?.throwIfAborted();

  return new Promise<Size>((resolve, reject) => {
    let frame = 0;
    const stop = () => { cancelAnimationFrame(frame); signal?.removeEventListener("abort", abort); };

    const abort = () => { stop(); reject(signal?.reason ?? new Error(appCopy.terminalPreparationCancelled)); };

    const measure = () => {
      if (isDisposed() || signal?.aborted || !prepared.isConnected) {
        abort();

        return;
      }

      if (settled() && (prepared.checkVisibility?.() ?? true) && prepared.clientWidth > 0 && prepared.clientHeight > 0) {
        const insets = hostInsets(prepared);
        const { width, height } = cellSize();
        const innerWidth = Math.max(0, prepared.clientWidth - insets.x);
        const innerHeight = Math.max(0, prepared.clientHeight - insets.y);
        const cols = Math.max(2, Math.floor(innerWidth / width));
        const rows = Math.max(1, Math.floor(innerHeight / height));

        stop();
        resolve({ cols, rows });

        return;
      }

      frame = requestAnimationFrame(measure);
    };

    // listener-owner: the preparation promise listens to its own launch controller's abort.
    signal?.addEventListener("abort", abort, { once: true });
    frame = requestAnimationFrame(measure);
  });
};

export const measureSurfaceRect = (surface: HTMLElement, host: HTMLElement | null): SurfaceRect => {
  const surfaceRect = surface.getBoundingClientRect();

  if (surfaceRect.width > 0 || surfaceRect.height > 0) {
    return { x: surfaceRect.x, y: surfaceRect.y, width: surfaceRect.width, height: surfaceRect.height };
  }

  const hostRect = host?.getBoundingClientRect();

  return hostRect
    ? { x: hostRect.x, y: hostRect.y, width: hostRect.width, height: hostRect.height }
    : { x: 0, y: 0, width: 0, height: 0 };
};

export const afterPaint = (): Promise<void> =>
  new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));

export const afterHoleCloses = (wasShown: boolean): Promise<void> =>
  wasShown && document.visibilityState !== "hidden" ? afterPaint() : Promise.resolve();

export const currentDpr = (): number => (window.devicePixelRatio > 0 ? window.devicePixelRatio : 1);

export const hasMeasuredRect = (rect: RectState | null): boolean =>
  rect !== null && (rect.visible || (rect.rect.width > 0 && rect.rect.height > 0));

export const isSurfaceHostVisible = (
  state: { disposed: boolean; parked: boolean; host: HTMLElement | null },
  rect: SurfaceRect,
): boolean =>
  !state.disposed
  && !state.parked
  && state.host !== null
  && rect.width > 0
  && rect.height > 0
  && !isElementHidden(state.host)
  && !isCoveredByChrome(state.host);

export const sameRectState = (a: RectState | null, b: RectState): boolean =>
  a !== null
  && a.rect.x === b.rect.x
  && a.rect.y === b.rect.y
  && a.rect.width === b.rect.width
  && a.rect.height === b.rect.height
  && a.dpr === b.dpr
  && a.visible === b.visible
  && (a.viewportWidth ?? 0) === (b.viewportWidth ?? 0)
  && (a.viewportHeight ?? 0) === (b.viewportHeight ?? 0);
