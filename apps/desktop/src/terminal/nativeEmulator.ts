import { makeEventListener } from "@solid-primitives/event-listener";
import { createEffect, createRoot, getOwner, onCleanup, runWithOwner, untrack, type Owner } from "solid-js";
import { logFailureAs } from "../app/log";
import { copy as appCopy } from "./copy";
import { layoutMoving } from "../resize/motion";
import { appSettings, followAppAppearance, terminalType } from "../settings/preferences";
import type { EchoProbe, Emulator, EmulatorFactory, Size } from "./emulator";
import { terminalTokens } from "./fonts";
import { nativeThemeFor } from "./theme";
import { attachNativeMenu } from "./nativeMenu";
import { allocateSurfaceId, callNativeNow, releaseSurfaceId, sameFontConfig, themeToPalette, ZERO_RECT, type FontConfig, type RectState } from "./nativeProtocol";
import { clearBubbleCutout, renameBubbleCutout, setBubbleCutoutFocused, setBubbleCutoutRect } from "./nativeBubbleCutout";
import { centerRevealSettled, claimCenterSlot, completeCenterReveal, deferCenterPark, hasLiveCenterBacking, releaseCenterSurface } from "./nativeCenterHandoff";
import { showAttachFailure } from "./nativeAttachFailure";
import { drawScrollbar } from "./nativeScrollbar";
import { subscribeNativeSurfaceEvents } from "./nativeSurfaceEvents";
import { afterHoleCloses, currentDpr, DEFAULT_SIZE, FIT_SETTLE_MS, hasMeasuredRect, isBubbleHost, isElementHidden, isSurfaceHostVisible, measureSurfaceRect, observeSurfaceLayout, prepareNativeHost, sameRectState } from "./nativeSurfaceGeometry";
import { attachNativeSurfaceInput, isExternalDomFocus, isExternalEditableFocus } from "./nativeSurfaceInput";
import { buildNativeQueryMethods, buildNativeScrollMethods } from "./nativeTerminalQueries";
import { createNativeState, type NativeState } from "./nativeState";

const RESTORE_REVEAL_TIMEOUT_MS = 150;

const clearFitTimer = (state: NativeState): void => {
  if (state.fitTimer !== null) { clearTimeout(state.fitTimer); state.fitTimer = null; }
};

const clearRestoreTimer = (state: NativeState): void => {
  if (state.restoreTimer !== null) { clearTimeout(state.restoreTimer); state.restoreTimer = null; }
};

const commitFit = (state: NativeState, fitted: Size, forceNotify = false): void => {
  if (state.disposed || !state.attached || untrack(layoutMoving)) return;

  state.hasFitted = true;
  state.needsImmediateFit = false;

  const engineChanged = !state.engineSize || state.engineSize.cols !== fitted.cols || state.engineSize.rows !== fitted.rows;
  const sizeChanged = fitted.cols !== state.currentSize.cols || fitted.rows !== state.currentSize.rows;

  if (engineChanged) {
    state.engineSize = { cols: fitted.cols, rows: fitted.rows };
    state.caller.fire("gpu_terminal_resize", { terminalId: state.surfaceId, cols: fitted.cols, rows: fitted.rows });
  }

  if (sizeChanged) state.currentSize = { cols: fitted.cols, rows: fitted.rows };

  if (sizeChanged || forceNotify) {
    for (const listener of state.resizeListeners) listener({ ...state.currentSize });
  }
};

const commitPendingFit = (state: NativeState): void => {
  const sent = state.lastSentRect;

  if (state.lastProposal && !state.parked && sent && hasMeasuredRect(sent) && sameRectState(state.lastProposal.rect, sent)) {
    commitFit(state, state.lastProposal.size, state.needsImmediateFit);
  }
};

const applyFit = (state: NativeState, fitted: Size | null, immediate = false): void => {
  if (state.disposed || !state.attached || !fitted || untrack(layoutMoving)) return;

  const mustCommitNow = immediate || !state.hasFitted || state.needsImmediateFit;
  const engineChanged = !state.engineSize || state.engineSize.cols !== fitted.cols || state.engineSize.rows !== fitted.rows;
  const sizeChanged = fitted.cols !== state.currentSize.cols || fitted.rows !== state.currentSize.rows;

  if (!sizeChanged && !engineChanged && !mustCommitNow) {
    state.hasFitted = true;
    clearFitTimer(state);

    return;
  }

  if (mustCommitNow) {
    clearFitTimer(state);
    commitFit(state, fitted, true);

    return;
  }

  clearFitTimer(state);
  state.fitTimer = setTimeout(() => {
    state.fitTimer = null;
    commitPendingFit(state);
  }, FIT_SETTLE_MS);
};

const updateFocusedState = (state: NativeState, focused: boolean): void => {
  if (focused) state.element.dataset.gpuFocused = "true";
  else delete state.element.dataset.gpuFocused;

  setBubbleCutoutFocused(state.surfaceId, focused && isBubbleHost(state.host));

  if (state.nativeFocused === focused) return;

  state.nativeFocused = focused;

  for (const listener of state.focusListeners) listener(focused);
};

const shouldReleaseNativeFocus = (state: NativeState): boolean =>
  state.nativeFocused || state.desiredNativeFocus || state.wantFocusOnVisible;

const sendNativeFocusCommand = (state: NativeState, focused: boolean): void => {
  state.focusQueue.send(
    focused,
    () => !state.disposed && state.attached && (!focused || (!state.parked && state.desiredNativeFocus && !isExternalEditableFocus(state.element))),
    () => state.surfaceId,
  );
};

const syncBubbleCutout = (state: NativeState, rect: RectState["rect"], wantVisible: boolean): void => {
  if (wantVisible && state.nativeVisible && isBubbleHost(state.host)) {
    setBubbleCutoutRect(state.surfaceId, rect);
    setBubbleCutoutFocused(state.surfaceId, state.nativeFocused);
  } else clearBubbleCutout(state.surfaceId);
};

const syncHostFlag = (state: NativeState, visible: boolean): void => {
  if (!state.host || !state.host.contains(state.element)) return;

  if (isBubbleHost(state.host)) {
    if (!state.parked && !state.disposed && !state.restoring && state.nativeVisible) state.host.dataset.gpuTerminal = "true";
    else delete state.host.dataset.gpuTerminal;

    return;
  }

  if (state.attached && !state.parked && !state.disposed && visible && hasLiveCenterBacking(state)) {
    state.host.dataset.gpuTerminal = "true";
  } else {
    delete state.host.dataset.gpuTerminal;
  }
};

const focusAfterReveal = (state: NativeState): void => {
  if (!state.nativeVisible || !state.wantFocusOnVisible || state.parked || state.rectInFlight || isExternalEditableFocus(state.element)) return;

  state.wantFocusOnVisible = false;
  state.desiredNativeFocus = true;
  sendNativeFocusCommand(state, true);
};

const applySetRectResult = (state: NativeState, next: RectState, fitted: Size): void => {
  if (state.disposed || !state.attached) return;

  state.lastProposal = { size: fitted, rect: next };

  const active = sameRectState(state.lastSentRect, next) && !state.parked;

  if (active && hasMeasuredRect(next)) applyFit(state, fitted);

  if (next.visible && active) {
    state.nativeVisible = true;
    syncHostFlag(state, true);
    syncBubbleCutout(state, next.rect, true);

    if (!isBubbleHost(state.host)) completeCenterReveal(state);
  } else if (!next.visible) {
    state.nativeVisible = false;
  }
};

const sendSetRect = (state: NativeState, next: RectState): void => {
  const hidingShown = !next.visible && state.lastSentRect?.visible === true;

  state.lastSentRect = next;
  state.rectInFlight = true;

  if (!next.visible) state.nativeVisible = false;

  const send = (): Promise<Size> => state.caller.call("gpu_terminal_set_rect", {
    terminalId: state.surfaceId,
    rect: next.rect,
    dpr: next.dpr,
    visible: next.visible,
    crop: state.crop.cols > 0 || state.crop.rows > 0 ? state.crop : undefined,
  });

  const centered = !!state.host && !isBubbleHost(state.host);

  void (hidingShown ? afterHoleCloses(true).then(() => centered ? centerRevealSettled(state) : undefined).then(send) : send())
    .then(fitted => applySetRectResult(state, next, fitted))
    .catch((error) => {
      logFailureAs(appCopy.gpuTerminalLog("gpu_terminal_set_rect"), undefined)(error);

      if (sameRectState(state.lastSentRect, next)) state.lastSentRect = null;

      if (next.visible) {
        state.nativeVisible = false;
        releaseCenterSurface(state);
        syncHostFlag(state, false);
      }
    })
    .finally(() => {
      state.rectInFlight = false;

      if (state.rectDirty && !state.disposed && state.attached) {
        const nextForce = state.rectDirtyForce;

        state.rectDirty = false;
        state.rectDirtyForce = false;
        syncRectNow(state, nextForce);
      }

      focusAfterReveal(state);
    });
};

const hideSurfaceNow = (state: NativeState): void => {
  state.nativeVisible = false;
  releaseCenterSurface(state);

  cancelRectFrame(state);

  syncHostFlag(state, false);
  clearBubbleCutout(state.surfaceId);

  if (state.disposed || !state.attached || (state.lastSentRect && !state.lastSentRect.visible)) return;

  if (state.rectInFlight) {
    state.rectDirty = true;
    state.rectDirtyForce = true;

    return;
  }

  sendSetRect(state, { rect: ZERO_RECT, dpr: currentDpr(), visible: false, viewportWidth: window.innerWidth, viewportHeight: window.innerHeight });
};

const claimVisibleHost = (state: NativeState, wantVisible: boolean): void => {
  if (!wantVisible) return;

  if (state.host && !isBubbleHost(state.host)) claimCenterSlot(state, state.host);

  syncHostFlag(state, true);
};

const syncRectNow = (state: NativeState, force = false): void => {
  if (state.disposed || !state.attached) return;

  const rect = measureSurfaceRect(state.surface, state.host);
  const wantVisible = isSurfaceHostVisible(state, rect);

  const next: RectState = {
    rect: wantVisible ? rect : ZERO_RECT,
    dpr: currentDpr(),
    visible: wantVisible && !state.restoring,
    viewportWidth: window.innerWidth,
    viewportHeight: window.innerHeight,
  };

  syncBubbleCutout(state, rect, next.visible);

  if (!wantVisible) {
    state.nativeVisible = false;
    releaseCenterSurface(state);
    syncHostFlag(state, false);
  }

  if (!force && sameRectState(state.lastSentRect, next)) {
    claimVisibleHost(state, wantVisible);

    return;
  }

  if (state.rectInFlight) {
    state.rectDirty = true;
    state.rectDirtyForce = state.rectDirtyForce || force;

    return;
  }

  claimVisibleHost(state, wantVisible);

  cancelRectFrame(state);

  sendSetRect(state, next);
};

const setNativeFocus = (state: NativeState, focused: boolean, notifyNative: boolean): void => {
  updateFocusedState(state, focused);

  if (!focused || notifyNative) state.surfaceInput.clearWebviewBlur();

  if (!notifyNative) {
    if (!focused && state.nativeVisible) state.wantFocusOnVisible = false;

    return;
  }

  state.desiredNativeFocus = focused;

  if (focused) {
    if (!state.attached) {
      state.wantFocusOnVisible = true;

      return;
    }

    if (!state.lastSentRect?.visible) syncRectNow(state);

    if (!state.nativeVisible) {
      state.wantFocusOnVisible = true;

      return;
    }

    state.wantFocusOnVisible = false;
    sendNativeFocusCommand(state, true);

    return;
  }

  state.wantFocusOnVisible = false;

  if (state.attached) sendNativeFocusCommand(state, false);
};

const focusTerminal = (state: NativeState): void => {
  if (state.disposed) return;

  state.surfaceInput.clearWebviewBlur();
  withSyncingFocus(state, () => { if (document.activeElement !== state.sentinel) state.sentinel.focus({ preventScroll: true }); });

  setNativeFocus(state, true, true);
};

const withSyncingFocus = (state: NativeState, run: () => void): void => {
  state.syncingFocusFromNative = true;

  try {
    run();
  } finally {
    state.syncingFocusFromNative = false;
  }
};

const dropSentinelFocus = (state: NativeState): void =>
  withSyncingFocus(state, () => { if (document.activeElement === state.sentinel) state.sentinel.blur(); });

const cancelRectFrame = (state: NativeState): void => {
  if (state.rectFrame !== null) { cancelAnimationFrame(state.rectFrame); state.rectFrame = null; }
};

const scheduleRectSync = (state: NativeState): void => {
  if (state.disposed || !state.attached || state.rectFrame !== null) return;

  state.rectFrame = requestAnimationFrame(() => {
    state.rectFrame = null;
    syncRectNow(state);
  });
};

const stopMovingLoop = (state: NativeState): void => {
  if (state.movingFrame !== null) { cancelAnimationFrame(state.movingFrame); state.movingFrame = null; }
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

const sendTheme = (state: NativeState): void => { if (!state.disposed && state.attached) state.caller.fire("gpu_terminal_set_theme", { terminalId: state.surfaceId, theme: themeToPalette(nativeThemeFor()) }); };

const sendFont = (state: NativeState, force = false): void => {
  if (state.disposed || !state.attached) return;

  const settings = untrack(appSettings);
  const type = untrack(terminalType);

  const next: FontConfig = {
    family: type.fontFamily || settings.fontFamily || terminalTokens.family,
    size: state.fontSize,
    lineHeight: type.lineHeight || settings.lineHeight || terminalTokens.lineHeight,
    weight: type.fontWeight,
    letterSpacing: type.letterSpacing,
  };

  if (!force && sameFontConfig(state.lastSentFont, next)) return;

  state.lastSentFont = next;
  state.cellHeight = Math.max(1, next.size * next.lineHeight);
  state.cellWidth = Math.max(1, next.size * 0.6);
  void state.caller.call("gpu_terminal_set_font", { terminalId: state.surfaceId, font: next }).then((missing) => {
    if (missing?.length) console.warn("Terminal font unavailable; using the fallback face", missing);
  }).catch(logFailureAs(appCopy.gpuTerminalLog("gpu_terminal_set_font"), undefined));
};

const detachObservers = (state: NativeState): void => {
  state.stopObservers?.();
  state.stopObservers = null;
};

const attachObservers = (state: NativeState, nextHost: HTMLElement): void => {
  detachObservers(state);
  state.stopObservers = observeSurfaceLayout(nextHost, state.surface, (immediateHide) => {
    if (state.disposed || !state.attached) return;

    if (immediateHide && state.lastSentRect?.visible && !isSurfaceHostVisible(state, measureSurfaceRect(state.surface, state.host))) {
      syncRectNow(state);

      return;
    }

    scheduleRectSync(state);
  });
};

const clearHostFlag = (state: NativeState): void => {
  if (state.host && state.host.contains(state.element) && state.host.dataset.gpuTerminal === "true") {
    delete state.host.dataset.gpuTerminal;
  }
};

const wireNativeSubscriptions = (state: NativeState): Promise<void> =>
  subscribeNativeSurfaceEvents({
    id: () => state.surfaceId,
    isDisposed: () => state.disposed,
    sentinel: state.sentinel,
    unlisteners: state.unlisteners,
    onInput: (bytes, userInput) => { for (const listener of state.inputListeners) listener(bytes, userInput); },
    onLink: (printed) => state.surfaceInput.deliverLink(printed, (item) => { for (const listener of state.linkListeners) listener(item); }),
    onHover: (segments, printed) => state.surfaceInput.setHover(segments, printed),
    onFrame: (selection, drawnWrites, cursorKeys) => {
      state.cachedSelection = selection;
      state.cursorKeys = cursorKeys;

      state.lastPlayKey = "";

      if (drawnWrites !== undefined) {
        state.drawnWrites = drawnWrites;

        if (drawnWrites >= state.lastWrite) state.probe?.rendered(state.id);
      }

      for (const listener of state.frameListeners) listener();
    },
    onRows: (rows, nextCellWidth) => {
      if (rows.height > 0) state.cellHeight = rows.height;

      if (nextCellWidth !== undefined && nextCellWidth > 0) state.cellWidth = nextCellWidth;

      for (const listener of state.rowsListeners) listener({ ...rows, cellWidth: state.cellWidth });
    },
    onScroll: (nextAtBottom, place, range) => {
      const restored = place !== null && place.line === state.lastScrollPlace?.line;

      state.atBottom = nextAtBottom;
      state.lastScrollPlace = place;

      if (range) {
        state.lastScrollRange = range;
        drawScrollbar(state, range, place, restored);
      }

      for (const listener of state.scrollListeners) listener();
    },
    onLost: () => {
      if (!state.attached) return;

      state.lost = true;

      if (state.host) showFailure(state, state.host);
      else state.attached = false;
    },
    onFocus: (focused) => {
      if (state.focusQueue.inFlight() > 0 && focused !== state.desiredNativeFocus) return;

      if (focused && !state.desiredNativeFocus && isExternalDomFocus(state.element)) {
        setNativeFocus(state, false, true);

        return;
      }

      state.desiredNativeFocus = focused;
      withSyncingFocus(state, () => {
        setNativeFocus(state, focused, false);

        if (!focused && document.activeElement === state.sentinel) state.sentinel.blur();
      });
    },
  });

const wireReactiveEffects = (state: NativeState, owner: Owner | null): void => {
  runWithOwner(owner, () => {
    attachNativeMenu(state.surface, () => state.cachedSelection);
    state.surfaceInput = attachNativeSurfaceInput({
      element: state.element,
      surface: state.surface,
      sentinel: state.sentinel,
      probe: state.probe,
      inputListeners: state.inputListeners,
      id: () => state.id,
      surfaceId: () => state.surfaceId,
      isDisposed: () => state.disposed,
      isAttached: () => state.attached,
      isParked: () => state.parked,
      isVisible: () => !state.parked && state.lastSentRect?.visible === true,
      cellMetrics: () => ({ width: state.cellWidth, height: state.cellHeight }),
      linkProbe: () => state.linkProbe,
      cursorKeys: () => state.cursorKeys,
      shouldReleaseNativeFocus: () => shouldReleaseNativeFocus(state),
      isSyncingFocusFromNative: () => state.syncingFocusFromNative,
      scheduleRectSync: () => scheduleRectSync(state),
      resyncOnWindowWake: () => {
        if (state.disposed || !state.attached || state.parked) return;

        syncRectNow(state, isSurfaceHostVisible(state, measureSurfaceRect(state.surface, state.host)));
      },
      focusTerminal: () => focusTerminal(state),
      setNativeFocus: (focused, notify) => setNativeFocus(state, focused, notify),
      returnFocusToSurface: () => { dropSentinelFocus(state); setNativeFocus(state, true, true); },
      sendNativeMouse: (mouse) => state.caller.call("gpu_terminal_mouse", { mouse }).catch(logFailureAs(appCopy.gpuTerminalLog("gpu_terminal_mouse"), undefined)),
    });

    const contrast = window.matchMedia?.("(prefers-contrast: more)");
    const forced = window.matchMedia?.("(forced-colors: active)");

    for (const query of [contrast, forced]) if (query) makeEventListener(query, "change", () => sendTheme(state));

    onCleanup(followAppAppearance(() => sendTheme(state)));

    createEffect(state.reservedKeys.read, state.reservedKeys.update);

    createEffect(() => {
      const type = terminalType();

      return [type.fontFamily, type.lineHeight] as const;
    }, () => {
      state.lastProposal = null;
      clearFitTimer(state);
      sendFont(state);
      syncRectNow(state, true);
    }, { defer: true });

    createEffect(layoutMoving, (moving) => {
      if (moving) startMovingLoop(state);
      else {
        stopMovingLoop(state);
        syncRectNow(state);
        commitPendingFit(state);
      }
    }, { defer: true });
  });
};

const fitNative = (state: NativeState): Size => {
  if (state.disposed || !state.host || isElementHidden(state.host)) return { ...state.currentSize };

  const rect = measureSurfaceRect(state.surface, state.host);

  if (rect.width <= 0 || rect.height <= 0) return { ...state.currentSize };

  syncRectNow(state);
  commitPendingFit(state);

  return { ...state.currentSize };
};

const setRestoringNative = (state: NativeState, restoring: boolean): void => {
  if (state.disposed) return;

  clearRestoreTimer(state);

  if (state.restoring === restoring) return;

  state.restoring = restoring;

  if (restoring) {
    state.restoreTimer = setTimeout(() => {
      state.restoreTimer = null;

      if (!state.disposed && state.restoring) {
        state.restoring = false;

        if (state.attached && !state.parked) syncRectNow(state, true);
      }
    }, RESTORE_REVEAL_TIMEOUT_MS);

    return;
  }

  if (state.attached && !state.parked) syncRectNow(state, true);
};

const showFailure = (state: NativeState, host: HTMLElement): void => {
  showAttachFailure(host, () => showNative(state, host));
  state.attached = false;
  state.engineSize = null;
  state.nativeVisible = false;
  state.lastSentRect = null;
  releaseCenterSurface(state); clearHostFlag(state);
};

const showNative = (state: NativeState, nextHost: HTMLElement, focus = true, crop: Size = { cols: 0, rows: 0 }): Size => {
  if (state.disposed) return { ...state.currentSize };
  state.crop = crop;

  if (state.host && state.host !== nextHost) clearHostFlag(state);

  if (!isBubbleHost(nextHost)) claimCenterSlot(state, nextHost);

  state.host = nextHost;
  state.parked = false;
  state.needsImmediateFit = true;
  nextHost.replaceChildren(state.element);
  attachObservers(state, nextHost);

  const dpr = currentDpr();

  if (!state.attached) {
    state.attached = true;
    state.lost = false;
    state.cursorKeys = false;
    state.engineSize = { ...DEFAULT_SIZE };
    state.lastProposal = null;
    state.hasFitted = false;
    state.nativeVisible = false;

    const attach = state.caller.call("gpu_terminal_attach", { terminalId: state.surfaceId, rect: ZERO_RECT, dpr })
      .then(() => {
        state.probe?.renderer(true, state.id);

        return true;
      })
      .catch((error) => {
        logFailureAs(appCopy.gpuTerminalLog("gpu_terminal_attach"), undefined)(error);
        state.probe?.renderer(false, state.id);

        if (!state.disposed) showFailure(state, nextHost);

        return false;
      });

    state.focusQueue.setAttach(attach);
    sendTheme(state);
    sendFont(state, true);
    state.reservedKeys.restart();
  }

  syncRectNow(state, true);

  if (!state.lastSentRect?.visible && !state.restoring) scheduleRectSync(state);

  const fitted = fitNative(state);

  if (focus || state.wantFocusOnVisible) focusTerminal(state);

  if (layoutMoving()) startMovingLoop(state);

  return fitted;
};

const parkNative = (state: NativeState): void => {
  if (state.disposed) return;

  const previousHost = state.host;
  const bubble = isBubbleHost(previousHost);

  state.parked = true;
  state.restoring = false;
  clearRestoreTimer(state);
  stopMovingLoop(state);
  clearFitTimer(state);

  cancelRectFrame(state);

  state.focusQueue.cancel();
  state.desiredNativeFocus = false;
  state.surfaceInput.clearWebviewBlur();
  state.surfaceInput.clearInteractive();

  if (state.nativeFocused || state.wantFocusOnVisible) setNativeFocus(state, false, false);

  detachObservers(state);
  clearBubbleCutout(state.surfaceId);

  if (!bubble && previousHost && deferCenterPark(state, previousHost)) {
    state.host = null;

    return;
  }

  if (bubble || !hasLiveCenterBacking(state)) clearHostFlag(state);

  state.host = null;
  state.nativeVisible = false;
  syncRectNow(state, true);
};

const prepareNative = async (
  state: NativeState,
  ready: Promise<void>,
  prepared: HTMLElement,
  settled = () => true,
  signal?: AbortSignal,
): Promise<Size> => {
  const size = await prepareNativeHost(
    ready,
    prepared,
    () => ({ width: state.cellWidth, height: state.cellHeight }),
    () => state.disposed,
    settled,
    signal,
  );

  state.currentSize = { ...size };

  return size;
};

const writeNative = (state: NativeState, bytes: Uint8Array, parsed?: () => void): void => {
  if (state.disposed) return;

  void state.caller.call("gpu_terminal_write", { terminalId: state.surfaceId, bytes })
    .catch(logFailureAs(appCopy.gpuTerminalLog("gpu_terminal_write"), undefined))
    .then((write) => {
      if (state.disposed) return;

      if (write !== undefined) {
        state.lastWrite = write;
        state.probe?.written(bytes, state.id);
      }

      parsed?.();

      if (write !== undefined && state.drawnWrites >= write) state.probe?.rendered(state.id);
    });
};

const disposeNative = (state: NativeState, stopListeners: () => void): void => {
  if (state.disposed) return;

  const wasShown = state.lastSentRect?.visible === true;

  state.disposed = true;
  state.nativeVisible = false;
  state.restoring = false;
  state.engineSize = null;
  clearRestoreTimer(state);
  releaseCenterSurface(state);

  state.focusQueue.cancel();
  state.desiredNativeFocus = false;
  state.lastProposal = null;
  state.wantFocusOnVisible = false;
  updateFocusedState(state, false);
  stopMovingLoop(state);
  clearFitTimer(state);
  state.surfaceInput.clearWebviewBlur();
  state.surfaceInput.clearInteractive();
  state.surfaceInput.cancelMove();

  cancelRectFrame(state);

  clearHostFlag(state);
  detachObservers(state);
  stopListeners();
  clearBubbleCutout(state.surfaceId);

  for (const unlisten of state.unlisteners.splice(0)) unlisten();

  if (state.attached || state.lost) {
    state.attached = false;
    const detachedId = state.surfaceId;

    void afterHoleCloses(wasShown).then(() => state.caller.call("gpu_terminal_detach", { terminalId: detachedId }))
      .catch(logFailureAs(appCopy.gpuTerminalLog("gpu_terminal_detach"), undefined))
      .finally(() => { releaseSurfaceId(detachedId); });
  } else {
    releaseSurfaceId(state.surfaceId);
  }

  state.element.remove();
  state.host = null;
};

const createNativeEmulatorInstance = (initialId: string, probe?: EchoProbe, scope?: string): Emulator => {
  const state = createNativeState(initialId, hideSurfaceNow, probe, scope);
  let owner: Owner | null = null;

  const stopListeners = createRoot(dispose => {
    owner = getOwner();

    return dispose;
  });

  const rawSentinelFocus = state.sentinel.focus.bind(state.sentinel);

  state.sentinel.focus = (options?: FocusOptions): void => {
    if (!state.syncingFocusFromNative) state.surfaceInput.clearWebviewBlur();

    rawSentinelFocus(options);

    if (!state.disposed && !state.parked && !state.syncingFocusFromNative && !state.nativeFocused && !state.wantFocusOnVisible && !state.surfaceInput.holdForDeadKey()) {
      setNativeFocus(state, true, true);
    }
  };

  const ready = wireNativeSubscriptions(state);

  wireReactiveEffects(state, owner);

  return {
    ready,
    prepare: (prepared, settled, signal) => prepareNative(state, ready, prepared, settled, signal),
    bind: (next) => {
      state.id = next;
      state.lastProposal = null;
      state.element.dataset.terminal = next;

      if (!state.attached && !state.lost) {
        const previousSurfaceId = state.surfaceId;

        releaseSurfaceId(previousSurfaceId);
        state.surfaceId = allocateSurfaceId(next, state.scope);
        renameBubbleCutout(previousSurfaceId, state.surfaceId);
      }
    },
    write: (bytes, parsed) => writeNative(state, bytes, parsed),
    setSize: (next) => {
      state.currentSize = { cols: next.cols, rows: next.rows };

      if (!state.disposed) {
        state.engineSize = { cols: next.cols, rows: next.rows };
        state.caller.fire("gpu_terminal_resize", { terminalId: state.surfaceId, cols: next.cols, rows: next.rows });
      }
    },
    setFontSize: (next) => {
      if (state.fontSize === next) return;

      state.fontSize = next;
      state.lastProposal = null;
      clearFitTimer(state);
      sendFont(state);
      syncRectNow(state, true);
    },
    reset: () => {
      state.surfaceInput.cancelScroll();
      state.atBottom = true;
      state.lastScrollPlace = null;
      state.cachedSelection = "";
      state.cursorKeys = false;
      state.cachedTurns = [];
      state.cachedPlayLines = [];
      state.lastPlayKey = "";
      state.cachedSerialized = null;

      if (!state.disposed) state.caller.fire("gpu_terminal_reset", { terminalId: state.surfaceId });
    },
    setPictures: (pictures) => {
      if (!state.disposed) state.caller.fire("gpu_terminal_set_pictures", { terminalId: state.surfaceId, pictures: pictures ?? null });
    },
    onInput: (listener) => { state.inputListeners.push(listener); },
    outputArrived: probe ? (bytes) => probe.arrived(bytes, state.id) : undefined,
    inputEncoding: probe ? (bytes) => probe.encoding(state.id, bytes) : undefined,
    inputEncoded: probe ? (bytes) => probe.encoded(state.id, bytes) : undefined,
    onLink: (listener, probe) => {
      state.linkProbe = probe ?? null;
      state.linkListeners.push(printed => {
        if (printed.kind !== "path" || probe?.kept(printed) !== false) listener(printed);
      });
    },
    onFrame: (listener) => { state.frameListeners.push(listener); },
    ...buildNativeQueryMethods(state),
    show: (nextHost, focus, crop) => showNative(state, nextHost, focus, crop),
    park: () => parkNative(state),
    compact: () => state.attached ? callNativeNow("gpu_terminal_compact", { terminalId: state.surfaceId }) : Promise.resolve(0),
    focus: () => focusTerminal(state),
    blur: () => {
      if (state.disposed) return;

      dropSentinelFocus(state);
      setNativeFocus(state, false, true);
    },
    isFocused: () => !state.disposed && state.nativeFocused,
    onFocusChange: (listener) => { state.focusListeners.push(listener); },
    fit: () => fitNative(state),
    isFitted: () => state.hasFitted && !state.needsImmediateFit,
    setRestoring: (restoring) => setRestoringNative(state, restoring),
    redraw: () => { syncRectNow(state, true); },
    onResize: (listener) => { state.resizeListeners.push(listener); },
    ...buildNativeScrollMethods(state),
    dispose: () => disposeNative(state, stopListeners),
  };
};

export const createNativeGpuEmulators = (probe?: EchoProbe, scope?: string): EmulatorFactory =>
  (initialId) => createNativeEmulatorInstance(initialId, probe, scope);
