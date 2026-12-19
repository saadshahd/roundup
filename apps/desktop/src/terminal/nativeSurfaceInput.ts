import { makeEventListener } from "@solid-primitives/event-listener";
import PQueue from "p-queue";
import { onCleanup } from "solid-js";
import { logFailureAs } from "../app/log";
import { copy as appCopy } from "./copy";
import type { EchoProbe } from "./emulator";
import { LINK_CLICK_MS } from "./linkGestures";
import type { Printed } from "./links";
import type { GpuMousePayload, HoverSegment } from "./nativeProtocol";
import { ENGINE_PADDING_X_CSS, ENGINE_PADDING_Y_CSS, mouseMods, moveButton, surfacePoint } from "./nativeSurfaceGeometry";

const CLICK_SLOP_CSS = 5;

const encoder = new TextEncoder();

export type NativeFocusQueue = {
  readonly inFlight: () => number;
  readonly setAttach: (attach: Promise<unknown>) => void;
  readonly cancel: () => void;
  readonly send: (focused: boolean, canRun: () => boolean, surfaceId: () => string) => void;
};

export const createNativeFocusQueue = (
  sendFocus: (terminalId: string, focused: boolean) => Promise<void>,
): NativeFocusQueue => {
  const queue = new PQueue({ concurrency: 1 });
  let seq = 0;
  let attach: Promise<unknown> | null = null;

  return {
    inFlight: () => queue.size + queue.pending,
    setAttach: (next) => {
      attach = next;
      void next.finally(() => { if (attach === next) attach = null; });
    },
    cancel: () => {
      seq += 1;
      queue.clear();
    },
    send: (focused, canRun, surfaceId) => {
      const token = ++seq;
      const pendingAttach = attach;

      queue.clear();

      void queue.add(async () => {
        if (pendingAttach) await pendingAttach;

        if (token !== seq || !canRun()) return;

        await sendFocus(surfaceId(), focused);
      }).catch(logFailureAs(appCopy.gpuTerminalLog("gpu_terminal_focus"), undefined));
    },
  };
};

export const isExternalDomFocus = (element: HTMLElement): boolean => {
  const active = document.activeElement;

  return active instanceof HTMLElement && active !== document.body && active !== document.documentElement && !element.contains(active);
};

export const isExternalEditableFocus = (element: HTMLElement): boolean => {
  const active = document.activeElement;

  return isExternalDomFocus(element) && active instanceof HTMLElement && active.matches('input, textarea, [contenteditable="true"]');
};

export type NativeSurfaceInput = {
  cancelMove: () => void;
  clearWebviewBlur: () => void;
  setHover: (segments: HoverSegment[] | null) => void;
  deliverLink: (printed: Printed, emit: (printed: Printed) => void) => void;
  clearInteractive: () => void;
};

export type NativeSurfaceInputDeps = {
  element: HTMLElement;
  surface: HTMLElement;
  sentinel: HTMLElement;
  probe: EchoProbe | undefined;
  inputListeners: ((bytes: Uint8Array, userInput?: boolean) => void)[];
  id: () => string;
  surfaceId: () => string;
  isDisposed: () => boolean;
  isAttached: () => boolean;
  isParked: () => boolean;
  isVisible: () => boolean;
  cellMetrics: () => { width: number; height: number };
  shouldReleaseNativeFocus: () => boolean;
  isSyncingFocusFromNative: () => boolean;
  scheduleRectSync: () => void;
  resyncOnWindowWake: () => void;
  focusTerminal: () => void;
  setNativeFocus: (focused: boolean, notifyNative: boolean) => void;
  sendNativeMouse: (mouse: GpuMousePayload) => void;
};

const createNativeLinkSurface = (
  surface: HTMLElement,
  cellMetrics: () => { width: number; height: number },
) => {
  let hoverMarks: HTMLElement[] = [];
  let linkTimer: ReturnType<typeof setTimeout> | undefined;
  let pendingLink: (() => void) | null = null;
  let releaseMode: "none" | "defer" | "immediate" | "suppressed" = "none";
  let lastDown: { time: number; x: number; y: number; count: number } | null = null;
  let pressedClickCount = 0;

  const setHover = (segments: HoverSegment[] | null): void => {
    for (const mark of hoverMarks) mark.remove();
    hoverMarks = [];

    if (!segments || segments.length === 0) {
      surface.style.cursor = "";

      return;
    }

    surface.style.cursor = "pointer";
    const { width, height } = cellMetrics();
    const padX = ENGINE_PADDING_X_CSS / 2;
    const padY = ENGINE_PADDING_Y_CSS / 2;

    for (const seg of segments) {
      if (seg.endCol <= seg.startCol) continue;

      const mark = surface.ownerDocument.createElement("div");

      mark.className = "target-underline";
      mark.setAttribute("aria-hidden", "true");
      mark.style.left = `${padX + seg.startCol * width}px`;
      mark.style.top = `${padY + seg.row * height}px`;
      mark.style.width = `${(seg.endCol - seg.startCol) * width}px`;
      mark.style.height = `${height}px`;
      surface.append(mark);
      hoverMarks.push(mark);
    }
  };

  const cancelPendingLink = (suppressInFlight = false): void => {
    clearTimeout(linkTimer);
    linkTimer = undefined;
    pendingLink = null;

    if (suppressInFlight && releaseMode === "defer") releaseMode = "suppressed";
  };

  const flushPendingLink = (): void => {
    const activate = pendingLink;

    cancelPendingLink();
    activate?.();
  };

  const deliverLink = (printed: Printed, emit: (printed: Printed) => void): void => {
    const mode = releaseMode;

    releaseMode = "none";

    if (mode === "suppressed") return;

    if (mode === "defer" && !(printed.kind === "url" && /^roundup:\/\//i.test(printed.url))) {
      cancelPendingLink();
      pendingLink = () => emit(printed);
      linkTimer = setTimeout(flushPendingLink, LINK_CLICK_MS);

      return;
    }

    emit(printed);
  };

  const clear = (): void => {
    cancelPendingLink(true);
    setHover(null);
    lastDown = null;
    pressedClickCount = 0;
  };

  const beginDown = (event: PointerEvent): number => {
    if (event.button !== 0) return event.detail;

    const point = surfacePoint(surface, event);

    const clickCount = event.detail > 0
      ? event.detail
      : lastDown !== null
        && event.timeStamp - lastDown.time <= LINK_CLICK_MS
        && Math.hypot(point.x - lastDown.x, point.y - lastDown.y) <= CLICK_SLOP_CSS
        ? lastDown.count + 1
        : 1;

    lastDown = { time: event.timeStamp, x: point.x, y: point.y, count: clickCount };
    pressedClickCount = clickCount;

    if (clickCount > 1) cancelPendingLink(true);
    else {
      flushPendingLink();
      releaseMode = "none";
    }

    return clickCount;
  };

  const finishUp = (event: PointerEvent): number => {
    const clickCount = event.button === 0 && pressedClickCount > 0 ? pressedClickCount : event.detail;

    if (event.button === 0) {
      pressedClickCount = 0;
      releaseMode = !event.metaKey && !event.ctrlKey && !event.altKey && clickCount === 1 ? "defer" : "immediate";
    }

    return clickCount;
  };

  const cancelPointer = (): void => {
    cancelPendingLink(true);
    pressedClickCount = 0;
  };

  return { setHover, deliverLink, clear, flushPendingLink, beginDown, finishUp, cancelPointer };
};

const attachSentinelFocusListeners = (deps: NativeSurfaceInputDeps): (() => void) => {
  let sentinelBlurredByWebview = false;

  makeEventListener(deps.sentinel, "focus", (event: FocusEvent) => {
    if (deps.isDisposed() || !deps.isAttached() || deps.isParked() || deps.isSyncingFocusFromNative()) return;

    if (event.relatedTarget === null) {
      if (sentinelBlurredByWebview) {
        sentinelBlurredByWebview = false;

        return;
      }

      if (deps.shouldReleaseNativeFocus()) return;
    }

    sentinelBlurredByWebview = false;
    deps.setNativeFocus(true, true);
  });
  makeEventListener(deps.sentinel, "keydown", (event: KeyboardEvent) => {
    if (deps.isDisposed() || event.isTrusted || event.metaKey || event.ctrlKey || event.altKey || event.key.length !== 1) return;

    event.preventDefault();
    const terminalId = deps.id();

    deps.probe?.input(terminalId);
    const text = deps.probe?.frame?.(event.key, terminalId) ?? event.key;
    const bytes = encoder.encode(text);

    for (const listener of deps.inputListeners) listener(bytes, true);
  });
  makeEventListener(deps.sentinel, "blur", (event: FocusEvent) => {
    if (deps.isDisposed() || !deps.isAttached() || deps.isSyncingFocusFromNative()) return;

    if (event.relatedTarget === null) {
      if (deps.shouldReleaseNativeFocus()) sentinelBlurredByWebview = true;

      return;
    }

    sentinelBlurredByWebview = false;

    if (event.relatedTarget instanceof Node && deps.element.contains(event.relatedTarget)) return;

    deps.setNativeFocus(false, true);
  });
  makeEventListener(document, "focusin", (event: FocusEvent) => {
    if (deps.isDisposed() || !deps.isAttached() || deps.isSyncingFocusFromNative()) return;

    if (event.target instanceof Node && deps.element.contains(event.target)) return;

    sentinelBlurredByWebview = false;

    if (!deps.shouldReleaseNativeFocus()) return;

    deps.setNativeFocus(false, true);
  });

  return () => {
    sentinelBlurredByWebview = false;
  };
};

const watchDprChanges = (isDisposed: () => boolean, onChange: () => void): (() => void) => {
  let stop: (() => void) | null = null;

  const arm = (): void => {
    stop?.();
    stop = null;

    if (isDisposed()) return;

    const dpr = window.devicePixelRatio > 0 ? window.devicePixelRatio : 1;
    const query = window.matchMedia?.(["(resolution:", String(dpr), "dppx)"].join(""));

    if (!query) return;

    stop = makeEventListener(query, "change", () => {
      arm();
      onChange();
    });
  };

  arm();

  return () => {
    stop?.();
    stop = null;
  };
};

export const attachNativeSurfaceInput = (deps: NativeSurfaceInputDeps): NativeSurfaceInput => {
  const sendMouse = (
    action: "down" | "move" | "up" | "scroll",
    event: PointerEvent | WheelEvent,
    deltas?: { deltaX: number; deltaY: number; precise: boolean; deltaMode: number },
    clickCountOverride?: number,
  ): void => {
    if (deps.isDisposed() || !deps.isAttached() || deps.isParked() || !deps.isVisible()) return;

    const point = surfacePoint(deps.surface, event);

    const button = action === "scroll"
      ? null
      : action === "move"
        ? moveButton(event.buttons)
        : event.button;

    deps.sendNativeMouse({
      terminalId: deps.surfaceId(),
      action,
      button,
      clickCount: action === "scroll" ? null : (clickCountOverride ?? event.detail),
      x: point.x,
      y: point.y,
      ...mouseMods(event),
      deltaX: deltas?.deltaX ?? null,
      deltaY: deltas?.deltaY ?? null,
      precise: deltas ? deltas.precise : null,
      deltaMode: deltas ? deltas.deltaMode : null,
    });
  };

  const sendControl = (action: "cancel" | "leave"): void => {
    if (deps.isDisposed() || !deps.isAttached() || deps.isParked() || !deps.isVisible()) return;

    deps.sendNativeMouse({
      terminalId: deps.surfaceId(),
      action,
      button: null,
      clickCount: null,
      x: 0,
      y: 0,
      shift: false,
      control: false,
      option: false,
      command: false,
      deltaX: null,
      deltaY: null,
      precise: null,
    });
  };

  const links = createNativeLinkSurface(deps.surface, deps.cellMetrics);

  const losePointer = (): void => {
    links.clear();
    sendControl("leave");
  };

  let pendingMove: { event: PointerEvent } | null = null;
  let moveFrame: number | null = null;

  const cancelMove = (): void => {
    if (moveFrame !== null) {
      cancelAnimationFrame(moveFrame);
      moveFrame = null;
    }

    pendingMove = null;
  };

  const queueMove = (event: PointerEvent): void => {
    pendingMove = { event };

    if (moveFrame === null) {
      moveFrame = requestAnimationFrame(() => {
        moveFrame = null;

        if (pendingMove && !deps.isDisposed()) {
          sendMouse("move", pendingMove.event);
          pendingMove = null;
        }
      });
    }
  };

  makeEventListener(window, "resize", deps.scheduleRectSync);
  makeEventListener(window, "focus", deps.resyncOnWindowWake);
  makeEventListener(window, "blur", losePointer);
  makeEventListener(window, "pageshow", deps.resyncOnWindowWake);
  makeEventListener(document, "visibilitychange", () => {
    if (document.visibilityState === "hidden") losePointer();
    else deps.resyncOnWindowWake();
  });
  makeEventListener(document, "pointerdown", (event: PointerEvent) => {
    if (event.target instanceof Node && deps.surface.contains(event.target)) return;

    links.flushPendingLink();
  }, true);

  const stopDpr = watchDprChanges(deps.isDisposed, deps.resyncOnWindowWake);

  onCleanup(() => {
    links.clear();
    stopDpr();
  });
  makeEventListener(deps.surface, "pointerdown", (event: PointerEvent) => {
    if (deps.isDisposed() || deps.isParked() || !deps.isVisible()) return;

    cancelMove();
    const clickCount = links.beginDown(event);

    deps.focusTerminal();
    sendMouse("down", event, undefined, clickCount);

    try {
      deps.surface.setPointerCapture(event.pointerId);
    } catch {
    }
  });
  makeEventListener(deps.surface, "pointermove", queueMove);
  makeEventListener(deps.surface, "pointerleave", () => {
    links.setHover(null);
    sendControl("leave");
  });
  makeEventListener(deps.surface, "pointerup", (event: PointerEvent) => {
    if (deps.isDisposed()) return;

    cancelMove();
    const clickCount = links.finishUp(event);

    sendMouse("up", event, undefined, clickCount);

    try {
      deps.surface.releasePointerCapture(event.pointerId);
    } catch {
    }
  });
  makeEventListener(deps.surface, "pointercancel", () => {
    if (deps.isDisposed()) return;

    cancelMove();
    links.cancelPointer();
    sendControl("cancel");
  });
  // listener-owner: the wheel belongs to the native viewport; the page must not scroll the pane under the hole.
  makeEventListener(deps.surface, "wheel", (event: WheelEvent) => {
    if (deps.isDisposed() || deps.isParked() || !deps.isVisible()) return;

    event.preventDefault();

    sendMouse("scroll", event, {
      deltaX: event.deltaX,
      deltaY: event.deltaY,
      precise: event.deltaMode === 0,
      deltaMode: event.deltaMode,
    });
  }, { passive: false });

  const clearWebviewBlur = attachSentinelFocusListeners(deps);

  return {
    cancelMove,
    clearWebviewBlur,
    setHover: links.setHover,
    deliverLink: links.deliverLink,
    clearInteractive: links.clear,
  };
};
