import { makeEventListener } from "@solid-primitives/event-listener";
import PQueue from "p-queue";
import { onCleanup } from "solid-js";
import { logFailureAs } from "../app/log";
import { deadKeyPressing } from "../keys/dead";
import { copy as appCopy } from "./copy";
import type { EchoProbe } from "./emulator";
import { LINK_CLICK_MS } from "./linkGestures";
import type { Printed } from "./links";
import type { GpuMousePayload, HoverSegment } from "./nativeProtocol";
import { ENGINE_PADDING_X_CSS, ENGINE_PADDING_Y_CSS, mouseMods, moveButton, surfacePoint } from "./nativeSurfaceGeometry";

const CLICK_SLOP_CSS = 5;

const MAX_PENDING_SCROLL_SLOTS = 4;

const encoder = new TextEncoder();

const SENTINEL_KEYS = new Map(Object.entries({
  Backspace: "\x7f",
  Enter: "\r",
  Tab: "\t",
  Escape: "\x1b",
  Delete: "\x1b[3~",
  ArrowUp: "\x1b[A",
  ArrowDown: "\x1b[B",
  ArrowRight: "\x1b[C",
  ArrowLeft: "\x1b[D",
  Home: "\x1b[H",
  End: "\x1b[F",
  PageUp: "\x1b[5~",
  PageDown: "\x1b[6~",
}));

const SHIFT_TAB = "\x1b[Z";

const SENTINEL_SHIFT_KEYS = new Map(Object.entries({
  Enter: "\x1b\r",
  ArrowUp: "\x1b[1;2A",
  ArrowDown: "\x1b[1;2B",
  ArrowRight: "\x1b[1;2C",
  ArrowLeft: "\x1b[1;2D",
}));

const SENTINEL_ALT_KEYS = new Map(Object.entries({
  Backspace: "\x1b\x7f",
  Enter: "\x1b\r",
  ArrowLeft: "\x1bb",
  ArrowRight: "\x1bf",
}));

const CTRL_EXTRA_KEYS = new Map(Object.entries({
  " ": "\x00",
  "2": "\x00",
  "3": "\x1b",
  "4": "\x1c",
  "5": "\x1d",
  "6": "\x1e",
  "7": "\x1f",
  "8": "\x7f",
  "/": "\x1f",
  "?": "\x7f",
}));

const ctrlKeyByte = (key: string): string | null => {
  if (key.length !== 1) return null;

  const code = key.toUpperCase().charCodeAt(0);

  if (code >= 0x40 && code <= 0x5f) return String.fromCharCode(code - 0x40);

  return CTRL_EXTRA_KEYS.get(key) ?? null;
};

export const sentinelKeyBytes = (event: KeyboardEvent): string | null => {
  if (event.isComposing || event.metaKey || event.key === "Dead") return null;

  if (event.ctrlKey) return event.altKey ? null : ctrlKeyByte(event.key);

  if (event.altKey) return SENTINEL_ALT_KEYS.get(event.key) ?? null;

  if (event.shiftKey) {
    if (event.key === "Tab") return SHIFT_TAB;

    const shifted = SENTINEL_SHIFT_KEYS.get(event.key);

    if (shifted) return shifted;
  }

  return SENTINEL_KEYS.get(event.key) ?? null;
};

const sameScrollSign = (a: number, b: number): boolean => (a === 0 && b === 0) || a * b > 0;

const canMergeScroll = (a: GpuMousePayload, b: GpuMousePayload): boolean =>
  a.terminalId === b.terminalId
  && a.deltaMode === b.deltaMode
  && a.precise === b.precise
  && a.shift === b.shift
  && a.control === b.control
  && a.option === b.option
  && a.command === b.command
  && sameScrollSign(a.deltaY ?? 0, b.deltaY ?? 0);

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
        if (pendingAttach && (await pendingAttach) === false) return;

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
  cancelScroll: () => void;
  clearWebviewBlur: () => void;
  holdForDeadKey: () => boolean;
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
  returnFocusToSurface: () => void;
  sendNativeMouse: (mouse: GpuMousePayload) => Promise<void> | void;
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

const attachSentinelFocusListeners = (deps: NativeSurfaceInputDeps) => {
  let sentinelBlurredByWebview = false;
  let composing = false;
  let deferred = false;

  const takeNativeFocus = (): void => {
    if (deps.isDisposed() || !deps.isAttached() || deps.isParked() || composing) return;

    if (document.activeElement !== deps.sentinel) return;

    deps.setNativeFocus(true, true);
  };

  const holdForDeadKey = (): boolean => {
    if (!deadKeyPressing()) return false;

    deferred = true;
    setTimeout(() => {
      if (composing || !deferred) return;
      deferred = false;
      takeNativeFocus();
    }, 0);

    return true;
  };

  makeEventListener(deps.sentinel, "compositionstart", () => { composing = true; });
  makeEventListener(deps.sentinel, "compositionend", (event: CompositionEvent) => {
    composing = false;

    if (event.data) for (const listener of deps.inputListeners) listener(encoder.encode(event.data), true);

    deps.sentinel.textContent = "";

    if (deferred) {
      deferred = false;
      takeNativeFocus();
    }
  });
  makeEventListener(deps.sentinel, "beforeinput", (event: InputEvent) => {
    if (!event.isComposing) event.preventDefault();
  });

  makeEventListener(deps.sentinel, "focus", (event: FocusEvent) => {
    if (deps.isDisposed() || !deps.isAttached() || deps.isParked() || deps.isSyncingFocusFromNative()) return;

    if (event.relatedTarget === null) {
      if (sentinelBlurredByWebview) {
        sentinelBlurredByWebview = false;

        return;
      }

      if (deps.shouldReleaseNativeFocus()) {
        if (!holdForDeadKey()) deps.returnFocusToSurface();

        return;
      }
    }

    sentinelBlurredByWebview = false;

    if (holdForDeadKey()) return;

    deps.setNativeFocus(true, true);
  });
  const printable = (event: KeyboardEvent): boolean => !deps.isDisposed() && !event.metaKey && !event.ctrlKey && !event.altKey && event.key.length === 1;

  const send = (text: string): void => {
    const bytes = encoder.encode(text);

    for (const listener of deps.inputListeners) listener(bytes, true);
  };

  makeEventListener(deps.sentinel, "keydown", (event: KeyboardEvent) => {
    if (deps.isDisposed()) return;

    if (!event.isTrusted && printable(event)) {
      event.preventDefault();
      const terminalId = deps.id();

      deps.probe?.input(terminalId);
      send(deps.probe?.frame?.(event.key, terminalId) ?? event.key);

      return;
    }

    const bytes = sentinelKeyBytes(event);

    if (bytes === null) return;

    event.preventDefault();
    send(bytes);
  });
  makeEventListener(deps.sentinel, "keypress", (event: KeyboardEvent) => {
    if (!printable(event)) return;

    event.preventDefault();
    send(event.key);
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

  return {
    clear: () => { sentinelBlurredByWebview = false; },
    holdForDeadKey,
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

const createNativeScrollCoalescer = (
  deps: Pick<NativeSurfaceInputDeps, "surface" | "surfaceId" | "sendNativeMouse">,
  canSend: () => boolean,
) => {
  let inFlight = false;
  const pending: GpuMousePayload[] = [];

  const cancel = (): void => {
    pending.length = 0;
  };

  const dispatch = (payload: GpuMousePayload): void => {
    const request = deps.sendNativeMouse(payload);

    if (!request) return;

    inFlight = true;
    void Promise.resolve(request).finally(() => {
      inFlight = false;

      if (!canSend()) {
        pending.length = 0;

        return;
      }

      const next = pending.shift();

      if (next) dispatch(next);
    });
  };

  const enqueue = (event: WheelEvent): void => {
    if (!canSend()) return;

    const point = surfacePoint(deps.surface, event);

    const payload: GpuMousePayload = {
      terminalId: deps.surfaceId(),
      action: "scroll",
      button: null,
      clickCount: null,
      x: point.x,
      y: point.y,
      ...mouseMods(event),
      deltaX: event.deltaX,
      deltaY: event.deltaY,
      precise: event.deltaMode === 0,
      deltaMode: event.deltaMode,
      wheelEvents: 1,
    };

    if (!inFlight) {
      dispatch(payload);

      return;
    }

    const tail = pending.at(-1);

    if (tail && canMergeScroll(tail, payload)) {
      tail.deltaX = (tail.deltaX ?? 0) + (payload.deltaX ?? 0);
      tail.deltaY = (tail.deltaY ?? 0) + (payload.deltaY ?? 0);
      tail.wheelEvents = (tail.wheelEvents ?? 1) + 1;
      tail.x = payload.x;
      tail.y = payload.y;

      return;
    }

    if (pending.length >= MAX_PENDING_SCROLL_SLOTS) pending.shift();

    pending.push(payload);
  };

  return { cancel, enqueue };
};

export const attachNativeSurfaceInput = (deps: NativeSurfaceInputDeps): NativeSurfaceInput => {
  const canSendSurfaceInput = (): boolean =>
    !deps.isDisposed() && deps.isAttached() && !deps.isParked() && deps.isVisible();

  const sendMouse = (
    action: "down" | "move" | "up",
    event: PointerEvent,
    clickCountOverride?: number,
  ): Promise<void> | undefined => {
    if (!canSendSurfaceInput()) return undefined;

    const point = surfacePoint(deps.surface, event);
    const button = action === "move" ? moveButton(event.buttons) : event.button;

    return (
      deps.sendNativeMouse({
        terminalId: deps.surfaceId(),
        action,
        button,
        clickCount: clickCountOverride ?? event.detail,
        x: point.x,
        y: point.y,
        ...mouseMods(event),
        deltaX: null,
        deltaY: null,
        precise: null,
        deltaMode: null,
      }) ?? undefined
    );
  };

  const scroll = createNativeScrollCoalescer(deps, canSendSurfaceInput);
  const cancelScroll = scroll.cancel;
  const queueScroll = scroll.enqueue;

  const sendControl = (action: "cancel" | "leave"): void => {
    if (!canSendSurfaceInput()) return;

    void deps.sendNativeMouse({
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
  let moveInFlight = false;

  const cancelMove = (): void => {
    pendingMove = null;
  };

  const flushMove = (): void => {
    if (moveInFlight || !pendingMove || deps.isDisposed()) return;

    const next = pendingMove;
    pendingMove = null;
    const promise = sendMouse("move", next.event);

    if (!promise) return;

    moveInFlight = true;
    void promise.finally(() => {
      moveInFlight = false;
      flushMove();
    });
  };

  const queueMove = (event: PointerEvent): void => {
    pendingMove = { event };
    flushMove();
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
    cancelMove();
    cancelScroll();
    links.clear();
    stopDpr();
  });
  makeEventListener(deps.surface, "pointerdown", (event: PointerEvent) => {
    if (deps.isDisposed() || deps.isParked() || !deps.isVisible()) return;

    cancelMove();
    const clickCount = links.beginDown(event);

    deps.focusTerminal();
    sendMouse("down", event, clickCount);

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

    sendMouse("up", event, clickCount);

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
    queueScroll(event);
  }, { passive: false });

  const { clear: clearWebviewBlur, holdForDeadKey } = attachSentinelFocusListeners(deps);

  return {
    cancelMove,
    cancelScroll,
    clearWebviewBlur,
    holdForDeadKey,
    setHover: links.setHover,
    deliverLink: links.deliverLink,
    clearInteractive: () => {
      cancelScroll();
      links.clear();
    },
  };
};
