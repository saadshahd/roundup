import { invokeTauri as invoke, type UnlistenFn } from "../app/tauri";
import { makeEventListener } from "@solid-primitives/event-listener";
import { createEffect, createRoot, getOwner, onCleanup, runWithOwner, untrack, type Owner } from "solid-js";
import { logFailureAs } from "../app/log";
import { copy as appCopy } from "./copy";
import { layoutMoving } from "../resize/motion";
import { appSettings, followAppAppearance, terminalType } from "../settings/preferences";
import type { EchoProbe, Emulator, EmulatorFactory, ScrollPlace, ScrollRange, Size, ViewRows } from "./emulator";
import { DEFAULT_FONT_SIZE } from "./fontSize";
import { terminalTokens } from "./fonts";
import type { Printed } from "./links";
import type { PlayLine } from "./playLines";
import { terminalThemeFor } from "./theme";
import type { TurnRows } from "./turns";
import { PLUGIN, themeToPalette, type FontConfig, type NativeCommand, type NativeCommandMap, type RectState, type SerializedScreen, type SurfaceRect } from "./nativeProtocol";
import { clearBubbleCutout, renameBubbleCutout, setBubbleCutoutFocused, setBubbleCutoutRect } from "./nativeBubbleCutout";
import { subscribeNativeSurfaceEvents } from "./nativeSurfaceEvents";
import { DEFAULT_SIZE, FIT_SETTLE_MS, hostInsets, isCoveredByChrome, isElementHidden, sameRectState } from "./nativeSurfaceGeometry";
import { attachNativeSurfaceInput } from "./nativeSurfaceInput";
import { buildNativeQueryMethods, buildNativeScrollMethods } from "./nativeTerminalQueries";

const callNativeNow = <K extends NativeCommand>(
  command: K,
  args: NativeCommandMap[K]["args"],
): Promise<NativeCommandMap[K]["result"]> =>
  invoke<NativeCommandMap[K]["result"]>(`${PLUGIN}${command}`, args);

type NativeCaller = {
  call: <K extends NativeCommand>(command: K, args: NativeCommandMap[K]["args"]) => Promise<NativeCommandMap[K]["result"]>;
  fire: <K extends NativeCommand>(command: K, args: NativeCommandMap[K]["args"]) => void;
};

const createNativeCaller = (): NativeCaller => {
  let queueTail: Promise<unknown> | null = null;

  const call: NativeCaller["call"] = (command, args) => {
    const run = queueTail === null
      ? callNativeNow(command, args)
      : queueTail.then(() => callNativeNow(command, args));

    const tail = run.then(
      () => { if (queueTail === tail) queueTail = null; },
      () => { if (queueTail === tail) queueTail = null; },
    );

    queueTail = tail;

    return run;
  };

  const fire: NativeCaller["fire"] = (command, args) => {
    void call(command, args).catch(logFailureAs(`gpu-terminal ${command}`, undefined));
  };

  return { call, fire };
};

const createNativeDom = (id: string) => {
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
  sentinel.setAttribute("aria-label", appCopy.terminal);

  surface.append(sentinel);
  element.append(surface);

  return { element, surface, sentinel };
};

type NativeState = {
  id: string;
  disposed: boolean;
  attached: boolean;
  parked: boolean;
  syncingFocusFromNative: boolean;
  nativeFocused: boolean;
  wantFocusOnVisible: boolean;
  hasFitted: boolean;
  desiredNativeFocus: boolean;
  focusCommandsInFlight: number;
  writesInFlight: number;
  frameDuringWrite: boolean;
  rectInFlight: boolean;
  rectDirty: boolean;
  rectDirtyForce: boolean;
  host: HTMLElement | null;
  currentSize: Size;
  fontSize: number;
  cellHeight: number;
  cellWidth: number;
  atBottom: boolean;
  lastScrollPlace: ScrollPlace | null;
  lastScrollRange: ScrollRange;
  cachedSelection: string;
  cachedSerialized: SerializedScreen | null;
  cachedTurns: TurnRows[];
  cachedPlayLines: PlayLine[];
  lastPlayKey: string;
  lastFindQuery: string;
  lastFindMatched: boolean;
  lastSentRect: RectState | null;
  lastSentFont: FontConfig | null;
  lastProposal: { size: Size; rect: RectState } | null;
  rectFrame: number | null;
  movingFrame: number | null;
  fitTimer: ReturnType<typeof setTimeout> | null;
  resizeObserver: ResizeObserver | null;
  hostObserver: MutationObserver | null;
  paneObserver: MutationObserver | null;
  ancestorObserver: MutationObserver | null;
  cancelMove: () => void;
  readonly element: HTMLDivElement;
  readonly surface: HTMLDivElement;
  readonly sentinel: HTMLDivElement;
  readonly caller: NativeCaller;
  readonly probe: EchoProbe | undefined;
  readonly inputListeners: ((bytes: Uint8Array, userInput?: boolean) => void)[];
  readonly linkListeners: ((printed: Printed) => void)[];
  readonly scrollListeners: (() => void)[];
  readonly frameListeners: (() => void)[];
  readonly rowsListeners: ((rows: ViewRows) => void)[];
  readonly resizeListeners: ((size: Size) => void)[];
  readonly focusListeners: ((focused: boolean) => void)[];
  readonly unlisteners: UnlistenFn[];
};

const createNativeState = (initialId: string, probe?: EchoProbe): NativeState => {
  const fontSize = untrack(() => appSettings().fontSize) || DEFAULT_FONT_SIZE;
  const { element, surface, sentinel } = createNativeDom(initialId);

  return {
    id: initialId,
    disposed: false,
    attached: false,
    parked: false,
    syncingFocusFromNative: false,
    nativeFocused: false,
    wantFocusOnVisible: false,
    hasFitted: false,
    desiredNativeFocus: false,
    focusCommandsInFlight: 0,
    writesInFlight: 0,
    frameDuringWrite: false,
    rectInFlight: false,
    rectDirty: false,
    rectDirtyForce: false,
    host: null,
    currentSize: { ...DEFAULT_SIZE },
    fontSize,
    cellHeight: Math.max(1, fontSize * terminalTokens.lineHeight),
    cellWidth: Math.max(1, fontSize * 0.6),
    atBottom: true,
    lastScrollPlace: null,
    lastScrollRange: { visibleRows: 0, totalRows: 0 },
    cachedSelection: "",
    cachedSerialized: null,
    cachedTurns: [],
    cachedPlayLines: [],
    lastPlayKey: "",
    lastFindQuery: "",
    lastFindMatched: true,
    lastSentRect: null,
    lastSentFont: null,
    lastProposal: null,
    rectFrame: null,
    movingFrame: null,
    fitTimer: null,
    resizeObserver: null,
    hostObserver: null,
    paneObserver: null,
    ancestorObserver: null,
    cancelMove: () => {},
    element,
    surface,
    sentinel,
    caller: createNativeCaller(),
    probe,
    inputListeners: [],
    linkListeners: [],
    scrollListeners: [],
    frameListeners: [],
    rowsListeners: [],
    resizeListeners: [],
    focusListeners: [],
    unlisteners: [],
  };
};

const measureRect = (state: NativeState): SurfaceRect => {
  const surfaceRect = state.surface.getBoundingClientRect();

  if (surfaceRect.width > 0 || surfaceRect.height > 0) {
    return { x: surfaceRect.x, y: surfaceRect.y, width: surfaceRect.width, height: surfaceRect.height };
  }

  const hostRect = state.host?.getBoundingClientRect();

  return hostRect
    ? { x: hostRect.x, y: hostRect.y, width: hostRect.width, height: hostRect.height }
    : { x: 0, y: 0, width: 0, height: 0 };
};

const currentDpr = (): number => (window.devicePixelRatio > 0 ? window.devicePixelRatio : 1);

const isSurfaceVisible = (state: NativeState, rect: SurfaceRect): boolean =>
  !state.disposed
  && !state.parked
  && state.host !== null
  && rect.width > 0
  && rect.height > 0
  && !isElementHidden(state.host)
  && !isCoveredByChrome(state.host);

const clearFitTimer = (state: NativeState): void => {
  if (state.fitTimer !== null) {
    clearTimeout(state.fitTimer);
    state.fitTimer = null;
  }
};

const commitFit = (state: NativeState, fitted: Size): void => {
  if (state.disposed || !state.attached || layoutMoving()) return;

  state.hasFitted = true;

  if (fitted.cols === state.currentSize.cols && fitted.rows === state.currentSize.rows) return;

  state.currentSize = { cols: fitted.cols, rows: fitted.rows };
  state.caller.fire("gpu_terminal_resize", { terminalId: state.id, cols: fitted.cols, rows: fitted.rows });

  for (const listener of state.resizeListeners) listener({ ...state.currentSize });
};

const applyFit = (state: NativeState, fitted: Size | null, immediate = false): void => {
  if (state.disposed || !state.attached || !fitted || layoutMoving()) return;

  if (fitted.cols === state.currentSize.cols && fitted.rows === state.currentSize.rows) {
    state.hasFitted = true;
    clearFitTimer(state);

    return;
  }

  if (immediate || !state.hasFitted) {
    clearFitTimer(state);
    commitFit(state, fitted);

    return;
  }

  clearFitTimer(state);
  state.fitTimer = setTimeout(() => {
    state.fitTimer = null;

    if (state.lastProposal && state.lastSentRect && state.lastSentRect.visible && sameRectState(state.lastProposal.rect, state.lastSentRect)) {
      commitFit(state, state.lastProposal.size);
    }
  }, FIT_SETTLE_MS);
};

const updateFocusedState = (state: NativeState, focused: boolean): void => {
  if (focused) state.element.dataset.gpuFocused = "true";
  else delete state.element.dataset.gpuFocused;

  setBubbleCutoutFocused(state.id, focused && Boolean(state.host?.closest(".bubble-body")));

  if (state.nativeFocused === focused) return;

  state.nativeFocused = focused;

  for (const listener of state.focusListeners) listener(focused);
};

const sendNativeFocusCommand = (state: NativeState, focused: boolean, onBlurSettled?: () => void): void => {
  state.focusCommandsInFlight += 1;
  const sent = state.caller.call("gpu_terminal_focus", { terminalId: state.id, focused });
  const settled = onBlurSettled ? sent.then(onBlurSettled) : sent;

  void settled
    .catch(logFailureAs(appCopy.gpuTerminalLog("gpu_terminal_focus"), undefined))
    .finally(() => { state.focusCommandsInFlight = Math.max(0, state.focusCommandsInFlight - 1); });
};

const syncRectNow = (state: NativeState, force = false): void => {
  if (state.disposed || !state.attached) return;

  const rect = measureRect(state);
  const dpr = currentDpr();
  const visible = isSurfaceVisible(state, rect);
  const next: RectState = { rect, dpr, visible };

  if (visible && state.host?.closest(".bubble-body")) {
    setBubbleCutoutRect(state.id, rect);
    setBubbleCutoutFocused(state.id, state.nativeFocused);
  } else clearBubbleCutout(state.id);

  if (!force && sameRectState(state.lastSentRect, next)) return;

  if (state.rectInFlight) {
    state.rectDirty = true;
    state.rectDirtyForce = state.rectDirtyForce || force;

    return;
  }

  const becameVisible = visible && !state.lastSentRect?.visible;

  state.lastSentRect = next;
  state.rectInFlight = true;
  void state.caller.call("gpu_terminal_set_rect", { terminalId: state.id, rect, dpr, visible })
    .then(fitted => {
      if (state.disposed) return;

      state.lastProposal = { size: fitted, rect: next };

      if (sameRectState(state.lastSentRect, next) && visible) applyFit(state, fitted);

      if (becameVisible && state.wantFocusOnVisible && !state.parked) {
        state.wantFocusOnVisible = false;
        state.desiredNativeFocus = true;
        sendNativeFocusCommand(state, true);
      }
    })
    .catch(logFailureAs(appCopy.gpuTerminalLog("gpu_terminal_set_rect"), undefined))
    .finally(() => {
      state.rectInFlight = false;

      if (state.rectDirty && !state.disposed && state.attached) {
        const nextForce = state.rectDirtyForce;

        state.rectDirty = false;
        state.rectDirtyForce = false;
        syncRectNow(state, nextForce);
      }
    });
};

const resyncDomEditableFocus = (state: NativeState): void => {
  if (state.disposed || state.nativeFocused) return;

  const active = document.activeElement;

  if (
    active instanceof HTMLElement
    && !state.element.contains(active)
    && active.matches('input, textarea, [contenteditable="true"]')
  ) {
    state.syncingFocusFromNative = true;

    try {
      active.blur();
      active.focus({ preventScroll: true });
    } finally {
      state.syncingFocusFromNative = false;
    }
  }
};

const setNativeFocus = (state: NativeState, focused: boolean, notifyNative: boolean): void => {
  updateFocusedState(state, focused);

  if (!notifyNative) {
    if (!focused && state.lastSentRect?.visible) state.wantFocusOnVisible = false;

    return;
  }

  state.desiredNativeFocus = focused;

  if (focused) {
    if (!state.attached) {
      state.wantFocusOnVisible = true;

      return;
    }

    if (!state.lastSentRect?.visible) syncRectNow(state);

    if (!state.lastSentRect?.visible) {
      state.wantFocusOnVisible = true;

      return;
    }

    state.wantFocusOnVisible = false;
    sendNativeFocusCommand(state, true);

    return;
  }

  state.wantFocusOnVisible = false;

  if (state.attached) sendNativeFocusCommand(state, false, () => resyncDomEditableFocus(state));
};

const focusTerminal = (state: NativeState): void => {
  if (state.disposed) return;

  state.syncingFocusFromNative = true;

  try {
    if (document.activeElement !== state.sentinel) state.sentinel.focus({ preventScroll: true });
  } finally {
    state.syncingFocusFromNative = false;
  }

  setNativeFocus(state, true, true);
};

const scheduleRectSync = (state: NativeState): void => {
  if (state.disposed || !state.attached || state.rectFrame !== null) return;

  state.rectFrame = requestAnimationFrame(() => {
    state.rectFrame = null;
    syncRectNow(state);
  });
};

const stopMovingLoop = (state: NativeState): void => {
  if (state.movingFrame !== null) {
    cancelAnimationFrame(state.movingFrame);
    state.movingFrame = null;
  }
};

const startMovingLoop = (state: NativeState): void => {
  if (state.disposed || !state.attached || state.movingFrame !== null) return;

  const tick = () => {
    state.movingFrame = null;

    if (state.disposed || !state.attached) return;

    syncRectNow(state);

    if (layoutMoving()) state.movingFrame = requestAnimationFrame(tick);
  };

  state.movingFrame = requestAnimationFrame(tick);
};

const sendTheme = (state: NativeState): void => {
  if (state.disposed || !state.attached) return;

  state.caller.fire("gpu_terminal_set_theme", { terminalId: state.id, theme: themeToPalette(terminalThemeFor()) });
};

const resolveFont = (state: NativeState): FontConfig => {
  const settings = untrack(appSettings);
  const type = untrack(terminalType);

  return {
    family: type.fontFamily || settings.fontFamily || terminalTokens.family,
    size: state.fontSize,
    lineHeight: type.lineHeight || settings.lineHeight || terminalTokens.lineHeight,
  };
};

const sendFont = (state: NativeState, force = false): void => {
  if (state.disposed || !state.attached) return;

  const next = resolveFont(state);

  if (
    !force
    && state.lastSentFont !== null
    && state.lastSentFont.family === next.family
    && state.lastSentFont.size === next.size
    && state.lastSentFont.lineHeight === next.lineHeight
  ) return;

  state.lastSentFont = next;
  state.cellHeight = Math.max(1, next.size * next.lineHeight);
  state.cellWidth = Math.max(1, next.size * 0.6);
  state.caller.fire("gpu_terminal_set_font", {
    terminalId: state.id,
    family: next.family,
    size: next.size,
    lineHeight: next.lineHeight,
  });
};

const detachObservers = (state: NativeState): void => {
  state.resizeObserver?.disconnect();
  state.resizeObserver = null;
  state.hostObserver?.disconnect();
  state.hostObserver = null;
  state.paneObserver?.disconnect();
  state.paneObserver = null;
  state.ancestorObserver?.disconnect();
  state.ancestorObserver = null;
};

const attachObservers = (state: NativeState, nextHost: HTMLElement): void => {
  detachObservers(state);

  if (typeof ResizeObserver !== "undefined") {
    state.resizeObserver = new ResizeObserver(() => scheduleRectSync(state));
    state.resizeObserver.observe(nextHost);
    state.resizeObserver.observe(state.surface);
  }

  if (typeof MutationObserver === "undefined") return;

  state.hostObserver = new MutationObserver(() => scheduleRectSync(state));
  state.hostObserver.observe(nextHost, {
    attributes: true,
    attributeFilter: ["hidden", "inert", "style", "class", "data-gpu-covered"],
  });

  const pane = nextHost.closest(".pane") ?? nextHost.parentElement;

  if (pane) {
    state.paneObserver = new MutationObserver(() => scheduleRectSync(state));
    state.paneObserver.observe(pane, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["hidden", "inert", "style", "data-main-area"],
    });
  }

  const ancestors = [
    nextHost.closest(".pane-host"),
    nextHost.closest(".project-center-content"),
    nextHost.closest(".bubble-frame"),
    nextHost.closest(".window"),
  ].filter((node): node is Element => node !== null);

  if (ancestors.length > 0) {
    state.ancestorObserver = new MutationObserver(() => scheduleRectSync(state));

    for (const ancestor of ancestors) {
      state.ancestorObserver.observe(ancestor, {
        attributes: true,
        attributeFilter: ["hidden", "inert", "style", "data-inactive", "data-main-area"],
      });
    }
  }
};

const clearHostFlag = (state: NativeState): void => {
  if (state.host && state.host.contains(state.element) && state.host.dataset.gpuTerminal === "true") {
    delete state.host.dataset.gpuTerminal;
  }
};

const wireNativeSubscriptions = (state: NativeState): Promise<void> =>
  subscribeNativeSurfaceEvents({
    id: () => state.id,
    isDisposed: () => state.disposed,
    sentinel: state.sentinel,
    unlisteners: state.unlisteners,
    onInput: (bytes, userInput) => { for (const listener of state.inputListeners) listener(bytes, userInput); },
    onLink: (printed) => { for (const listener of state.linkListeners) listener(printed); },
    onFrame: (selection) => {
      if (selection !== undefined) state.cachedSelection = selection;

      state.lastPlayKey = "";

      if (state.writesInFlight > 0) state.frameDuringWrite = true;

      state.probe?.rendered(state.id);

      for (const listener of state.frameListeners) listener();
    },
    onRows: (rows, nextCellWidth) => {
      if (rows.height > 0) state.cellHeight = rows.height;

      if (nextCellWidth !== undefined && nextCellWidth > 0) state.cellWidth = nextCellWidth;

      for (const listener of state.rowsListeners) listener(rows);
    },
    onScroll: (nextAtBottom, place, range) => {
      state.atBottom = nextAtBottom;
      state.lastScrollPlace = place;

      if (range) state.lastScrollRange = range;

      for (const listener of state.scrollListeners) listener();
    },
    onFocus: (focused) => {
      if (state.focusCommandsInFlight > 0 && focused !== state.desiredNativeFocus) return;

      const wasFocused = state.nativeFocused;

      state.syncingFocusFromNative = true;

      try {
        setNativeFocus(state, focused, false);

        if (focused) {
          if (!wasFocused && state.host && !state.parked && document.activeElement !== state.sentinel) {
            state.sentinel.focus({ preventScroll: true });
          }
        } else if (document.activeElement === state.sentinel) {
          state.sentinel.blur();
        }
      } finally {
        state.syncingFocusFromNative = false;
      }
    },
  });

const wireReactiveEffects = (state: NativeState, owner: Owner | null): void => {
  runWithOwner(owner, () => {
    ({ cancelMove: state.cancelMove } = attachNativeSurfaceInput({
      element: state.element,
      surface: state.surface,
      sentinel: state.sentinel,
      probe: state.probe,
      inputListeners: state.inputListeners,
      id: () => state.id,
      isDisposed: () => state.disposed,
      isAttached: () => state.attached,
      isParked: () => state.parked,
      isNativeFocused: () => state.nativeFocused,
      isSyncingFocusFromNative: () => state.syncingFocusFromNative,
      scheduleRectSync: () => scheduleRectSync(state),
      focusTerminal: () => focusTerminal(state),
      setNativeFocus: (focused, notify) => setNativeFocus(state, focused, notify),
      sendNativeMouse: (mouse) => state.caller.fire("gpu_terminal_mouse", { mouse }),
    }));

    const contrast = window.matchMedia?.("(prefers-contrast: more)");
    const forced = window.matchMedia?.("(forced-colors: active)");

    for (const query of [contrast, forced]) if (query) makeEventListener(query, "change", () => sendTheme(state));

    onCleanup(followAppAppearance(() => sendTheme(state)));

    createEffect(() => {
      const type = terminalType();

      return [type.fontFamily, type.lineHeight] as const;
    }, () => {
      sendFont(state);
      syncRectNow(state, true);
    }, { defer: true });

    createEffect(layoutMoving, (moving) => {
      if (moving) startMovingLoop(state);
      else {
        stopMovingLoop(state);
        scheduleRectSync(state);
      }
    }, { defer: true });
  });
};

const fitNative = (state: NativeState): Size => {
  if (state.disposed || !state.host || isElementHidden(state.host)) return { ...state.currentSize };

  const rect = measureRect(state);

  if (rect.width <= 0 || rect.height <= 0) return { ...state.currentSize };

  syncRectNow(state);

  if (state.lastProposal && state.lastSentRect && state.lastSentRect.visible && sameRectState(state.lastProposal.rect, state.lastSentRect)) {
    applyFit(state, state.lastProposal.size, true);
  }

  return { ...state.currentSize };
};

const showNative = (state: NativeState, nextHost: HTMLElement, focus = true): Size => {
  if (state.disposed) return { ...state.currentSize };

  if (state.host && state.host !== nextHost) clearHostFlag(state);

  state.host = nextHost;
  state.parked = false;
  state.host.dataset.gpuTerminal = "true";
  nextHost.replaceChildren(state.element);
  attachObservers(state, nextHost);

  const rect = measureRect(state);
  const dpr = currentDpr();

  if (!state.attached) {
    state.attached = true;
    state.lastProposal = null;
    state.hasFitted = false;
    void state.caller.call("gpu_terminal_attach", { terminalId: state.id, rect, dpr })
      .catch(logFailureAs(appCopy.gpuTerminalLog("gpu_terminal_attach"), undefined));
    state.probe?.renderer(true, state.id);
    sendTheme(state);
    sendFont(state, true);
  }

  syncRectNow(state, true);

  if (!state.lastSentRect?.visible) scheduleRectSync(state);

  const fitted = fitNative(state);

  if (focus || state.wantFocusOnVisible) focusTerminal(state);

  if (layoutMoving()) startMovingLoop(state);

  return fitted;
};

const parkNative = (state: NativeState): void => {
  if (state.disposed) return;

  state.parked = true;
  stopMovingLoop(state);
  clearFitTimer(state);

  if (state.rectFrame !== null) {
    cancelAnimationFrame(state.rectFrame);
    state.rectFrame = null;
  }

  if (state.nativeFocused || state.wantFocusOnVisible) setNativeFocus(state, false, false);

  clearHostFlag(state);
  detachObservers(state);
  state.host = null;
  clearBubbleCutout(state.id);
  syncRectNow(state, true);
};

const prepareNative = async (
  state: NativeState,
  ready: Promise<void>,
  prepared: HTMLElement,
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
      if (state.disposed || signal?.aborted || !prepared.isConnected) {
        abort();

        return;
      }

      if (settled() && (prepared.checkVisibility?.() ?? true) && prepared.clientWidth > 0 && prepared.clientHeight > 0) {
        const insets = hostInsets(prepared);
        const innerWidth = Math.max(0, prepared.clientWidth - insets.x);
        const innerHeight = Math.max(0, prepared.clientHeight - insets.y);
        const cols = Math.max(2, Math.floor(innerWidth / state.cellWidth));
        const rows = Math.max(1, Math.floor(innerHeight / state.cellHeight));

        state.currentSize = { cols, rows };
        stop();
        resolve({ ...state.currentSize });

        return;
      }

      frame = requestAnimationFrame(measure);
    };

    // listener-owner: the preparation promise listens to its own launch controller's abort.
    signal?.addEventListener("abort", abort, { once: true });
    frame = requestAnimationFrame(measure);
  });
};

const writeNative = (state: NativeState, bytes: Uint8Array, parsed?: () => void): void => {
  if (state.disposed) return;

  state.writesInFlight += 1;
  void state.caller.call("gpu_terminal_write", { terminalId: state.id, bytes: Array.from(bytes) })
    .catch(logFailureAs(appCopy.gpuTerminalLog("gpu_terminal_write"), undefined))
    .finally(() => {
      state.writesInFlight = Math.max(0, state.writesInFlight - 1);

      if (!state.disposed) {
        state.probe?.written(bytes, state.id);
        parsed?.();

        if (state.frameDuringWrite && state.writesInFlight === 0) {
          state.frameDuringWrite = false;
          state.probe?.rendered(state.id);
        }
      }
    });
};

const disposeNative = (state: NativeState, stopListeners: () => void): void => {
  if (state.disposed) return;

  state.disposed = true;
  state.lastProposal = null;
  state.wantFocusOnVisible = false;
  updateFocusedState(state, false);
  stopMovingLoop(state);
  clearFitTimer(state);
  state.cancelMove();

  if (state.rectFrame !== null) {
    cancelAnimationFrame(state.rectFrame);
    state.rectFrame = null;
  }

  clearHostFlag(state);
  detachObservers(state);
  stopListeners();
  clearBubbleCutout(state.id);

  for (const unlisten of state.unlisteners.splice(0)) unlisten();

  if (state.attached) {
    state.attached = false;
    state.caller.fire("gpu_terminal_detach", { terminalId: state.id });
  }

  state.element.remove();
  state.host = null;
};

const createNativeEmulatorInstance = (initialId: string, probe?: EchoProbe): Emulator => {
  const state = createNativeState(initialId, probe);
  let owner: Owner | null = null;

  const stopListeners = createRoot(dispose => {
    owner = getOwner();

    return dispose;
  });

  const rawSentinelFocus = state.sentinel.focus.bind(state.sentinel);

  state.sentinel.focus = (options?: FocusOptions): void => {
    rawSentinelFocus(options);

    if (!state.disposed && !state.parked && !state.syncingFocusFromNative && !state.nativeFocused && !state.wantFocusOnVisible) {
      setNativeFocus(state, true, true);
    }
  };

  const ready = wireNativeSubscriptions(state);

  wireReactiveEffects(state, owner);

  return {
    ready,
    prepare: (prepared, settled, signal) => prepareNative(state, ready, prepared, settled, signal),
    bind: (next) => {
      renameBubbleCutout(state.id, next);
      state.id = next;
      state.lastProposal = null;
      state.element.dataset.terminal = next;
    },
    write: (bytes, parsed) => writeNative(state, bytes, parsed),
    setSize: (next) => {
      state.currentSize = { cols: next.cols, rows: next.rows };

      if (!state.disposed) state.caller.fire("gpu_terminal_resize", { terminalId: state.id, cols: next.cols, rows: next.rows });
    },
    setFontSize: (next) => {
      if (state.fontSize === next) return;

      state.fontSize = next;
      sendFont(state);
      syncRectNow(state, true);
    },
    reset: () => {
      state.atBottom = true;
      state.lastScrollPlace = null;
      state.cachedSelection = "";
      state.cachedTurns = [];
      state.cachedPlayLines = [];
      state.lastPlayKey = "";
      state.cachedSerialized = null;

      if (!state.disposed) state.caller.fire("gpu_terminal_reset", { terminalId: state.id });
    },
    setPictures: (pictures) => {
      if (!state.disposed) state.caller.fire("gpu_terminal_set_pictures", { terminalId: state.id, pictures: pictures ?? null });
    },
    onInput: (listener) => { state.inputListeners.push(listener); },
    outputArrived: probe ? (bytes) => probe.arrived(bytes, state.id) : undefined,
    inputEncoding: probe ? (bytes) => probe.encoding(state.id, bytes) : undefined,
    inputEncoded: probe ? (bytes) => probe.encoded(state.id, bytes) : undefined,
    onLink: (listener) => { state.linkListeners.push(listener); },
    onFrame: (listener) => { state.frameListeners.push(listener); },
    ...buildNativeQueryMethods(state),
    show: (nextHost, focus) => showNative(state, nextHost, focus),
    park: () => parkNative(state),
    focus: () => focusTerminal(state),
    blur: () => {
      if (state.disposed) return;

      state.syncingFocusFromNative = true;

      try {
        if (document.activeElement === state.sentinel) state.sentinel.blur();
      } finally {
        state.syncingFocusFromNative = false;
      }

      setNativeFocus(state, false, true);
    },
    isFocused: () => !state.disposed && state.nativeFocused,
    onFocusChange: (listener) => { state.focusListeners.push(listener); },
    fit: () => fitNative(state),
    redraw: () => { syncRectNow(state, true); },
    onResize: (listener) => { state.resizeListeners.push(listener); },
    ...buildNativeScrollMethods(state),
    dispose: () => disposeNative(state, stopListeners),
  };
};

export const createNativeGpuEmulators = (probe?: EchoProbe): EmulatorFactory =>
  (initialId) => createNativeEmulatorInstance(initialId, probe);
