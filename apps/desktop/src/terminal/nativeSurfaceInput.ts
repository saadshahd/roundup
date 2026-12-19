import { makeEventListener } from "@solid-primitives/event-listener";
import { onCleanup } from "solid-js";
import type { EchoProbe } from "./emulator";
import type { GpuMousePayload } from "./nativeProtocol";
import { mouseMods, moveButton, surfacePoint } from "./nativeSurfaceGeometry";

const encoder = new TextEncoder();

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
  isNativeFocused: () => boolean;
  isSyncingFocusFromNative: () => boolean;
  scheduleRectSync: () => void;
  resyncOnWindowWake: () => void;
  focusTerminal: () => void;
  setNativeFocus: (focused: boolean, notifyNative: boolean) => void;
  sendNativeMouse: (mouse: GpuMousePayload) => void;
};

export const attachNativeSurfaceInput = (deps: NativeSurfaceInputDeps) => {
  const sendMouse = (
    action: "down" | "move" | "up" | "scroll",
    event: PointerEvent | WheelEvent,
    deltas?: { deltaX: number; deltaY: number; precise: boolean },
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
      clickCount: action === "scroll" ? null : event.detail,
      x: point.x,
      y: point.y,
      ...mouseMods(event),
      deltaX: deltas?.deltaX ?? null,
      deltaY: deltas?.deltaY ?? null,
      precise: deltas ? deltas.precise : null,
    });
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
  makeEventListener(window, "pageshow", deps.resyncOnWindowWake);
  makeEventListener(document, "visibilitychange", () => {
    if (document.visibilityState !== "hidden") deps.resyncOnWindowWake();
  });

  let stopDpr: (() => void) | null = null;

  const armDpr = (): void => {
    stopDpr?.();
    stopDpr = null;

    if (deps.isDisposed()) return;

    const dpr = window.devicePixelRatio > 0 ? window.devicePixelRatio : 1;
    const query = window.matchMedia?.(["(resolution:", String(dpr), "dppx)"].join(""));

    if (!query) return;

    stopDpr = makeEventListener(query, "change", () => {
      armDpr();
      deps.resyncOnWindowWake();
    });
  };

  armDpr();
  onCleanup(() => {
    stopDpr?.();
    stopDpr = null;
  });
  makeEventListener(deps.surface, "pointerdown", (event: PointerEvent) => {
    if (deps.isDisposed() || deps.isParked() || !deps.isVisible()) return;

    cancelMove();
    deps.focusTerminal();
    sendMouse("down", event);

    try {
      deps.surface.setPointerCapture(event.pointerId);
    } catch {
    }
  });
  makeEventListener(deps.surface, "pointermove", queueMove);
  makeEventListener(deps.surface, "pointerup", (event: PointerEvent) => {
    if (deps.isDisposed()) return;

    cancelMove();
    sendMouse("up", event);

    try {
      deps.surface.releasePointerCapture(event.pointerId);
    } catch {
    }
  });
  makeEventListener(deps.surface, "pointercancel", (event: PointerEvent) => {
    if (!deps.isDisposed()) sendMouse("up", event);
  });
  // listener-owner: the wheel belongs to the native viewport; the page must not scroll the pane under the hole.
  makeEventListener(deps.surface, "wheel", (event: WheelEvent) => {
    if (deps.isDisposed() || deps.isParked() || !deps.isVisible()) return;

    event.preventDefault();

    sendMouse("scroll", event, {
      deltaX: event.deltaX,
      deltaY: event.deltaY,
      precise: event.deltaMode === 0,
    });
  }, { passive: false });
  makeEventListener(deps.sentinel, "focus", () => {
    if (!deps.isDisposed() && deps.isAttached() && !deps.isParked() && !deps.isSyncingFocusFromNative()) {
      deps.setNativeFocus(true, true);
    }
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

    if (event.relatedTarget === null) return;

    if (event.relatedTarget instanceof Node && deps.element.contains(event.relatedTarget)) return;

    deps.setNativeFocus(false, true);
  });
  makeEventListener(document, "focusin", (event: FocusEvent) => {
    if (deps.isDisposed() || !deps.isAttached() || !deps.isNativeFocused() || deps.isSyncingFocusFromNative()) return;

    if (event.target instanceof Node && deps.element.contains(event.target)) return;

    deps.setNativeFocus(false, true);
  });

  return { cancelMove };
};
