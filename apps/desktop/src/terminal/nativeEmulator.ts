import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { makeEventListener } from "@solid-primitives/event-listener";
import { createEffect, createRoot, getOwner, onCleanup, runWithOwner, untrack, type Owner } from "solid-js";
import { logFailureAs } from "../app/log";
import { copy as appCopy } from "./copy";
import { layoutMoving } from "../resize/motion";
import { appSettings, followAppAppearance, terminalType } from "../settings/preferences";
import type { EmulatorFactory, ScrollPlace, ScrollRange, Size, ViewRows } from "./emulator";
import { DEFAULT_FONT_SIZE } from "./fontSize";
import { terminalTokens } from "./fonts";
import type { Printed } from "./links";
import type { PlayLine } from "./playLines";
import { terminalThemeFor, type TerminalTheme } from "./theme";
import type { TurnRows } from "./turns";
import { PLUGIN, matchesTerminal, parseLinkPayload, themeToPalette, type FocusPayload, type FontConfig, type FramePayload, type InputPayload, type LinkPayload, type NativeCommand, type NativeCommandMap, type RectState, type RowsPayload, type ScrollPayload, type SerializedScreen, type SurfaceRect, type ThemePalette } from "./nativeProtocol";

const DEFAULT_SIZE: Size = { cols: 80, rows: 24 };


const encoder = new TextEncoder();

const isElementHidden = (element: HTMLElement): boolean => {
  if (!element.isConnected || element.closest("[hidden], [inert]")) return true;

  if (element.closest(".window[data-main-area]")) return true;

  const style = getComputedStyle(element);

  return style.display === "none" || style.visibility === "hidden";
};

const isCoveredByOverlay = (host: HTMLElement): boolean => {
  if (host.dataset.gpuCovered === "true") return true;

  const pane = host.closest(".pane");

  if (pane?.querySelector(".changes-view:not([hidden])")) return true;

  const body = host.closest(".pane-body");

  if (body?.querySelector(".map-view, .project-map, .empty-state, .pane-door, .pane-group")) return true;

  return false;
};

const sameRectState = (a: RectState | null, b: RectState): boolean =>
  a !== null
  && a.rect.x === b.rect.x
  && a.rect.y === b.rect.y
  && a.rect.width === b.rect.width
  && a.rect.height === b.rect.height
  && a.dpr === b.dpr
  && a.visible === b.visible;

const callNativeNow = <K extends NativeCommand>(
  command: K,
  args: NativeCommandMap[K]["args"],
): Promise<NativeCommandMap[K]["result"]> =>
  invoke<NativeCommandMap[K]["result"]>(`${PLUGIN}${command}`, args);

/**
 * Native GPU terminal emulator backed by the `gpu-terminal` Tauri plugin (`libghostty-vt` + `wgpu`).
 * Keeps `.pane-screen` transparent so the native `NSView` behind `WKWebView` shines through while
 * all `Pane.tsx` overlays, focus targets, and `registerKeys` chords stay interactive on top.
 */
export const createNativeGpuEmulators = (): EmulatorFactory => {
  return (initialId) => {
    // Every command waits for the attach before it, so theme, font, rect and focus never reach a session that is not attached yet.
    let attaching: Promise<unknown> = Promise.resolve();

    const callNative = <K extends NativeCommand>(
      command: K,
      args: NativeCommandMap[K]["args"],
    ): Promise<NativeCommandMap[K]["result"]> => attaching.then(() => callNativeNow(command, args));

    const fireNative = <K extends NativeCommand>(
      command: K,
      args: NativeCommandMap[K]["args"],
    ): void => {
      void callNative(command, args).catch(logFailureAs(`gpu-terminal ${command}`, undefined));
    };

    let id = initialId;
    let disposed = false;
    let attached = false;
    let parked = false;
    let syncingFocusFromNative = false;
    let host: HTMLElement | null = null;
    let currentSize: Size = { ...DEFAULT_SIZE };
    let fontSize = untrack(() => appSettings().fontSize) || DEFAULT_FONT_SIZE;
    let cellHeight = Math.max(1, fontSize * terminalTokens.lineHeight);
    let cellWidth = Math.max(1, fontSize * 0.6);

    let atBottom = true;
    let lastScrollPlace: ScrollPlace | null = null;
    let lastScrollRange: ScrollRange = { visibleRows: 0, totalRows: 0 };

    let cachedSelection = "";
    let cachedSerialized: SerializedScreen | null = null;
    let cachedTurns: TurnRows[] = [];
    let cachedPlayLines: PlayLine[] = [];
    let lastPlayKey = "";
    let lastFindQuery = "";
    let lastFindMatched = true;
    let lastSentRect: RectState | null = null;
    let lastSentFont: FontConfig | null = null;
    let lastProposal: { size: Size; rect: RectState } | null = null;

    let rectFrame: number | null = null;
    let movingFrame: number | null = null;
    let resizeObserver: ResizeObserver | null = null;
    let hostObserver: MutationObserver | null = null;
    let paneObserver: MutationObserver | null = null;

    const inputListeners: ((bytes: Uint8Array, userInput?: boolean) => void)[] = [];
    const linkListeners: ((printed: Printed) => void)[] = [];
    const scrollListeners: (() => void)[] = [];
    const frameListeners: (() => void)[] = [];
    const rowsListeners: ((rows: ViewRows) => void)[] = [];
    const resizeListeners: ((size: Size) => void)[] = [];
    const unlisteners: UnlistenFn[] = [];

    // Sentinel element inside `.pane-screen` so `inScreen`, `provideFocusTarget("pane.terminal")`,
    // `screens.ts` focus tracking (`[data-terminal]`), and `registerKeys` chords work identically to xterm.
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
    sentinel.setAttribute("aria-label", "Terminal");

    surface.append(sentinel);
    element.append(surface);

    let owner: Owner | null = null;

    const stopListeners = createRoot(dispose => {
      owner = getOwner();

      return dispose;
    });

    const within = (attach: () => void) => { runWithOwner(owner, attach); };

    const measureRect = (): SurfaceRect => {
      const surfaceRect = surface.getBoundingClientRect();

      if (surfaceRect.width > 0 || surfaceRect.height > 0) {
        return { x: surfaceRect.x, y: surfaceRect.y, width: surfaceRect.width, height: surfaceRect.height };
      }

      const hostRect = host?.getBoundingClientRect();

      if (hostRect) {
        return { x: hostRect.x, y: hostRect.y, width: hostRect.width, height: hostRect.height };
      }

      return { x: 0, y: 0, width: 0, height: 0 };
    };

    const currentDpr = (): number => (window.devicePixelRatio > 0 ? window.devicePixelRatio : 1);

    const isSurfaceVisible = (rect: SurfaceRect): boolean => {
      if (disposed || parked || !host) return false;

      if (rect.width <= 0 || rect.height <= 0) return false;

      if (isElementHidden(host) || isCoveredByOverlay(host)) return false;

      return true;
    };

    // The engine returns the grid its own crop_fit math proposes for the rect (with its framing
    // padding and real rasterized cell metrics). The grid follows it, and the PTY resize follows
    // the grid through `onResize` → `screens.resize`; a rect that changes while layoutMoving()
    // defers to Pane's refit-on-settle (U389), so a drag resizes neither per frame.
    const applyFit = (fitted: Size | null): void => {
      if (disposed || !attached || !fitted || layoutMoving()) return;

      if (fitted.cols === currentSize.cols && fitted.rows === currentSize.rows) return;

      currentSize = { cols: fitted.cols, rows: fitted.rows };
      fireNative("gpu_terminal_resize", { terminalId: id, cols: fitted.cols, rows: fitted.rows });

      for (const listener of resizeListeners) listener({ ...currentSize });
    };

    const syncRectNow = (force = false): void => {
      if (disposed || !attached) return;

      const rect = measureRect();
      const dpr = currentDpr();
      const visible = isSurfaceVisible(rect);
      const next: RectState = { rect, dpr, visible };

      if (!force && sameRectState(lastSentRect, next)) return;

      lastSentRect = next;
      void callNative("gpu_terminal_set_rect", { terminalId: id, rect, dpr, visible })
        .then(fitted => {
          if (disposed) return;

          lastProposal = { size: fitted, rect: next };

          // A newer rect may have gone out while this answer was in flight; its own answer wins.
          if (sameRectState(lastSentRect, next)) applyFit(fitted);
        })
        .catch(logFailureAs("gpu-terminal gpu_terminal_set_rect", undefined));
    };

    const scheduleRectSync = (): void => {
      if (disposed || !attached || rectFrame !== null) return;

      rectFrame = requestAnimationFrame(() => {
        rectFrame = null;
        syncRectNow();
      });
    };

    const stopMovingLoop = (): void => {
      if (movingFrame !== null) {
        cancelAnimationFrame(movingFrame);
        movingFrame = null;
      }
    };

    const startMovingLoop = (): void => {
      if (disposed || !attached || movingFrame !== null) return;

      const tick = () => {
        movingFrame = null;

        if (disposed || !attached) return;

        syncRectNow();

        if (layoutMoving()) movingFrame = requestAnimationFrame(tick);
      };

      movingFrame = requestAnimationFrame(tick);
    };

    const sendTheme = (): void => {
      if (disposed || !attached) return;

      fireNative("gpu_terminal_set_theme", { terminalId: id, theme: themeToPalette(terminalThemeFor()) });
    };

    const resolveFont = (): FontConfig => {
      const settings = untrack(appSettings);
      const type = untrack(terminalType);

      return {
        family: type.fontFamily || settings.fontFamily || terminalTokens.family,
        size: fontSize,
        lineHeight: type.lineHeight || settings.lineHeight || terminalTokens.lineHeight,
      };
    };

    const sendFont = (force = false): void => {
      if (disposed || !attached) return;

      const next = resolveFont();

      if (
        !force
        && lastSentFont !== null
        && lastSentFont.family === next.family
        && lastSentFont.size === next.size
        && lastSentFont.lineHeight === next.lineHeight
      ) return;

      lastSentFont = next;
      cellHeight = Math.max(1, next.size * next.lineHeight);
      cellWidth = Math.max(1, next.size * 0.6);
      fireNative("gpu_terminal_set_font", {
        terminalId: id,
        family: next.family,
        size: next.size,
        lineHeight: next.lineHeight,
      });
    };

    const subscribeEvents = async (): Promise<void> => {
      const registrations: Promise<UnlistenFn>[] = [
        listen<InputPayload>("gpu-terminal:input", ({ payload }) => {
          if (disposed || !matchesTerminal(payload, id)) return;

          const bytes = Uint8Array.from(payload.bytes ?? []);
          const userInput = payload.userInput ?? payload.user_input ?? true;

          for (const listener of inputListeners) listener(bytes, userInput);
        }),
        listen<LinkPayload>("gpu-terminal:link", ({ payload }) => {
          if (disposed || !matchesTerminal(payload, id)) return;

          const printed = parseLinkPayload(payload);

          if (!printed) return;

          for (const listener of linkListeners) listener(printed);
        }),
        listen<FramePayload>("gpu-terminal:frame", ({ payload }) => {
          if (disposed || !matchesTerminal(payload, id)) return;

          if (payload.selection !== undefined) cachedSelection = payload.selection;

          lastPlayKey = "";

          for (const listener of frameListeners) listener();
        }),
        listen<RowsPayload>("gpu-terminal:rows", ({ payload }) => {
          if (disposed || !matchesTerminal(payload, id)) return;

          if (payload.height > 0) cellHeight = payload.height;

          if (payload.cellWidth !== undefined && payload.cellWidth > 0) cellWidth = payload.cellWidth;

          const rows: ViewRows = { height: payload.height, count: payload.count, cursor: payload.cursor ?? null };

          for (const listener of rowsListeners) listener(rows);
        }),
        listen<ScrollPayload>("gpu-terminal:scroll", ({ payload }) => {
          if (disposed || !matchesTerminal(payload, id)) return;

          const nextAtBottom = payload.isAtBottom ?? payload.is_at_bottom ?? true;

          atBottom = nextAtBottom;
          lastScrollPlace = nextAtBottom
            ? null
            : { line: payload.line ?? 0, anchor: payload.anchor ?? "" };

          const visibleRows = payload.visibleRows ?? payload.visible_rows;
          const totalRows = payload.totalRows ?? payload.total_rows;

          if (visibleRows !== undefined && totalRows !== undefined) {
            lastScrollRange = { visibleRows, totalRows };
          }

          for (const listener of scrollListeners) listener();
        }),
        listen<FocusPayload>("gpu-terminal:focus", ({ payload }) => {
          if (disposed || !matchesTerminal(payload, id)) return;

          syncingFocusFromNative = true;

          try {
            if (payload.focused) {
              if (document.activeElement !== sentinel) sentinel.focus({ preventScroll: true });
            } else if (document.activeElement === sentinel) {
              sentinel.blur();
            }
          } finally {
            syncingFocusFromNative = false;
          }
        }),
      ];

      const settled = await Promise.allSettled(registrations);

      for (const result of settled) {
        if (result.status !== "fulfilled") continue;

        if (disposed) result.value();
        else unlisteners.push(result.value);
      }
    };

    const ready = subscribeEvents();

    const detachObservers = (): void => {
      resizeObserver?.disconnect();
      resizeObserver = null;
      hostObserver?.disconnect();
      hostObserver = null;
      paneObserver?.disconnect();
      paneObserver = null;
    };

    const attachObservers = (nextHost: HTMLElement): void => {
      detachObservers();

      if (typeof ResizeObserver !== "undefined") {
        resizeObserver = new ResizeObserver(() => scheduleRectSync());
        resizeObserver.observe(nextHost);
      }

      if (typeof MutationObserver !== "undefined") {
        hostObserver = new MutationObserver(() => scheduleRectSync());
        hostObserver.observe(nextHost, {
          attributes: true,
          attributeFilter: ["hidden", "inert", "style", "class", "data-gpu-covered"],
        });

        const pane = nextHost.closest(".pane") ?? nextHost.parentElement;

        if (pane) {
          paneObserver = new MutationObserver(() => scheduleRectSync());
          paneObserver.observe(pane, {
            childList: true,
            subtree: true,
            attributes: true,
            attributeFilter: ["hidden", "inert", "data-main-area"],
          });
        }
      }
    };

    const clearHostFlag = (): void => {
      if (host?.dataset.gpuTerminal === "true") delete host.dataset.gpuTerminal;
    };

    // Mouse over the transparent hole: the WKWebView hit-tests every pixel, so the native view
    // never sees AppKit mouse events; pointer and wheel are forwarded over IPC and the engine
    // encodes them (selection, links, SGR mouse) from the same events the AppKit view would get.
    const mouseMods = (event: PointerEvent | WheelEvent) => ({
      shift: event.shiftKey,
      control: event.ctrlKey,
      option: event.altKey,
      command: event.metaKey,
    });

    const surfacePoint = (event: PointerEvent | WheelEvent) => {
      const box = surface.getBoundingClientRect();

      return { x: event.clientX - box.left, y: event.clientY - box.top };
    };

    const sendMouse = (
      action: "down" | "move" | "up" | "scroll",
      event: PointerEvent | WheelEvent,
      deltas?: { deltaX: number; deltaY: number },
    ): void => {
      if (disposed || !attached) return;

      const point = surfacePoint(event);

      fireNative("gpu_terminal_mouse", {
        terminalId: id,
        action,
        button: action === "scroll" ? null : event.button,
        clickCount: action === "scroll" ? null : event.detail,
        x: point.x,
        y: point.y,
        ...mouseMods(event),
        deltaX: deltas?.deltaX ?? null,
        deltaY: deltas?.deltaY ?? null,
        precise: deltas ? true : null,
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

          if (pendingMove && !disposed) {
            sendMouse("move", pendingMove.event);
            pendingMove = null;
          }
        });
      }
    };

    within(() => {
      makeEventListener(window, "resize", scheduleRectSync);
      makeEventListener(element, "pointerdown", (event: PointerEvent) => {
        if (disposed) return;

        cancelMove();
        sentinel.focus({ preventScroll: true });

        if (attached) fireNative("gpu_terminal_focus", { terminalId: id, focused: true });

        sendMouse("down", event);

        // Capture so a drag that leaves the hole keeps reporting moves until the button lifts.
        try {
          element.setPointerCapture(event.pointerId);
        } catch {
          // A pointer that is already gone cannot be captured; moves then follow the element only.
        }
      });
      makeEventListener(element, "pointermove", queueMove);
      makeEventListener(element, "pointerup", (event: PointerEvent) => {
        if (disposed) return;

        cancelMove();
        sendMouse("up", event);

        try {
          element.releasePointerCapture(event.pointerId);
        } catch {
          // The capture may already be gone with the pointer.
        }
      });
      makeEventListener(element, "pointercancel", (event: PointerEvent) => {
        if (!disposed) sendMouse("up", event);
      });
      // listener-owner: the wheel belongs to the native viewport; the page must not scroll the pane under the hole.
      makeEventListener(element, "wheel", (event: WheelEvent) => {
        if (disposed) return;

        event.preventDefault();

        // AppKit scrolls up into history on positive deltas; the DOM scrolls down on them.
        sendMouse("scroll", event, { deltaX: -event.deltaX, deltaY: -event.deltaY });
      }, { passive: false });
      makeEventListener(sentinel, "focus", () => {
        if (!disposed && attached && !syncingFocusFromNative) {
          fireNative("gpu_terminal_focus", { terminalId: id, focused: true });
        }
      });
      makeEventListener(sentinel, "blur", () => {
        if (!disposed && attached && !syncingFocusFromNative) {
          fireNative("gpu_terminal_focus", { terminalId: id, focused: false });
        }
      });

      const contrast = window.matchMedia?.("(prefers-contrast: more)");
      const forced = window.matchMedia?.("(forced-colors: active)");

      for (const query of [contrast, forced]) if (query) makeEventListener(query, "change", sendTheme);

      onCleanup(followAppAppearance(sendTheme));

      createEffect(() => {
        const type = terminalType();

        return [type.fontFamily, type.lineHeight] as const;
      }, () => {
        sendFont();
        // New cell metrics change the grid the rect fits; this set_rect is queued after the
        // set_font command, so the engine proposes with the new metrics.
        syncRectNow(true);
      }, { defer: true });

      createEffect(layoutMoving, (moving) => {
        if (moving) startMovingLoop();
        else {
          stopMovingLoop();
          scheduleRectSync();
        }
      }, { defer: true });
    });

    const fit = (): Size => {
      if (disposed || !host || isElementHidden(host)) return { ...currentSize };

      const rect = measureRect();

      if (rect.width <= 0 || rect.height <= 0) return { ...currentSize };

      // The engine's own crop_fit math (framing padding, rasterized metrics) owns the grid: every
      // set_rect answer is cached, and a settled refit applies the last proposal without a new IPC
      // round trip. A rect that changed while layoutMoving() was deferred (U389) lands here.
      syncRectNow();

      if (lastProposal && lastSentRect && sameRectState(lastProposal.rect, lastSentRect)) applyFit(lastProposal.size);

      return { ...currentSize };
    };

    const show = (nextHost: HTMLElement, focus = true): Size => {
      if (disposed) return { ...currentSize };

      if (host && host !== nextHost) clearHostFlag();

      host = nextHost;
      parked = false;
      host.dataset.gpuTerminal = "true";
      nextHost.replaceChildren(element);
      attachObservers(nextHost);

      const rect = measureRect();
      const dpr = currentDpr();

      if (!attached) {
        attached = true;
        lastProposal = null;
        attaching = callNativeNow("gpu_terminal_attach", { terminalId: id, rect, dpr })
          .catch(logFailureAs("gpu-terminal gpu_terminal_attach", undefined));
        sendTheme();
        sendFont(true);
      }

      syncRectNow(true);

      const fitted = fit();

      if (focus) {
        sentinel.focus({ preventScroll: true });
        fireNative("gpu_terminal_focus", { terminalId: id, focused: true });
      }

      if (layoutMoving()) startMovingLoop();

      return fitted;
    };

    const park = (): void => {
      if (disposed) return;

      parked = true;
      stopMovingLoop();

      if (rectFrame !== null) {
        cancelAnimationFrame(rectFrame);
        rectFrame = null;
      }

      clearHostFlag();
      detachObservers();
      syncRectNow(true);
    };

    return {
      ready,
      // A Terminal the user opens is fitted before it exists: measure the host by this view's cell size, and attach on the first `show` after `bind`.
      prepare: async (prepared, settled = () => true, signal) => {
        signal?.throwIfAborted();
        await ready;
        signal?.throwIfAborted();

        return new Promise<Size>((resolve, reject) => {
          let frame = 0;
          const stop = () => { cancelAnimationFrame(frame); signal?.removeEventListener("abort", abort); };

          const abort = () => { stop(); reject(signal?.reason ?? new Error(appCopy.terminalPreparationCancelled)); };

          const measure = () => {
            if (disposed || signal?.aborted || !prepared.isConnected) { abort();

 return; }

            if (settled() && (prepared.checkVisibility?.() ?? true) && prepared.clientWidth > 0 && prepared.clientHeight > 0) {
              const cols = Math.max(2, Math.floor(prepared.clientWidth / cellWidth));
              const rows = Math.max(1, Math.floor(prepared.clientHeight / cellHeight));
              currentSize = { cols, rows };
              stop();
              resolve({ ...currentSize });

              return;
            }

            frame = requestAnimationFrame(measure);
          };

          // listener-owner: the preparation promise listens to its own launch controller's abort.
          signal?.addEventListener("abort", abort, { once: true });
          frame = requestAnimationFrame(measure);
        });
      },
      bind: (next) => {
        id = next;
        lastProposal = null;
        element.dataset.terminal = next;
      },
      write: (bytes, parsed) => {
        if (disposed) return;

        void callNative("gpu_terminal_write", { terminalId: id, bytes: Array.from(bytes) })
          .catch(logFailureAs("gpu-terminal gpu_terminal_write", undefined))
          .finally(() => {
            if (!disposed) parsed?.();
          });
      },
      setSize: (next) => {
        currentSize = { cols: next.cols, rows: next.rows };

        if (!disposed) fireNative("gpu_terminal_resize", { terminalId: id, cols: next.cols, rows: next.rows });
      },
      setFontSize: (next) => {
        if (fontSize === next) return;

        fontSize = next;
        sendFont();
        // New rasterized cell metrics change the grid the rect fits; this set_rect is queued after
        // the set_font command, so the engine proposes with the new metrics.
        syncRectNow(true);
      },
      reset: () => {
        atBottom = true;
        lastScrollPlace = null;
        cachedSelection = "";
        cachedTurns = [];
        cachedPlayLines = [];
        lastPlayKey = "";
        cachedSerialized = null;

        if (!disposed) fireNative("gpu_terminal_reset", { terminalId: id });
      },
      setPictures: (pictures) => {
        if (!disposed) fireNative("gpu_terminal_set_pictures", { terminalId: id, pictures: pictures ?? null });
      },
      onInput: (listener) => { inputListeners.push(listener); },
      onLink: (listener) => { linkListeners.push(listener); },
      serialize: () => {
        if (!disposed) {
          void callNative("gpu_terminal_serialize", { terminalId: id })
            .then((screen) => { if (!disposed && screen) cachedSerialized = screen; })
            .catch(logFailureAs("gpu-terminal gpu_terminal_serialize", undefined));
        }

        return cachedSerialized ?? { ...currentSize, data: "" };
      },
      selection: () => {
        if (!disposed) {
          void callNative("gpu_terminal_selection", { terminalId: id })
            .then((text) => { if (!disposed) cachedSelection = text; })
            .catch(logFailureAs("gpu-terminal gpu_terminal_selection", undefined));
        }

        return cachedSelection;
      },
      find: (query, backwards = false) => {
        if (query === "") return false;

        if (!disposed) {
          void callNative("gpu_terminal_find", { terminalId: id, query, backwards })
            .then((matched) => {
              if (!disposed) {
                lastFindQuery = query;
                lastFindMatched = matched;
              }
            })
            .catch(logFailureAs("gpu-terminal gpu_terminal_find", undefined));
        }

        return lastFindQuery === query ? lastFindMatched : true;
      },
      turns: () => {
        if (!disposed) {
          void callNative("gpu_terminal_turns", { terminalId: id })
            .then((rows) => {
              if (!disposed && Array.isArray(rows)) {
                cachedTurns = rows.map(row => ({
                  first: row.first,
                  last: row.last,
                  exit: row.exit ?? null,
                  cwd: row.cwd ?? null,
                  command: row.command ?? null,
                }));
              }
            })
            .catch(logFailureAs("gpu-terminal gpu_terminal_turns", undefined));
        }

        return cachedTurns;
      },
      playLines: (printed) => {
        if (printed.length === 0) return [];

        const key = printed.join("\0");

        if (!disposed && key !== lastPlayKey) {
          lastPlayKey = key;
          void callNative("gpu_terminal_play_lines", { terminalId: id, printed: [...printed] })
            .then((matches) => {
              if (!disposed && Array.isArray(matches)) {
                cachedPlayLines = matches;

                for (const listener of frameListeners) listener();
              }
            })
            .catch(logFailureAs("gpu-terminal gpu_terminal_play_lines", undefined));
        }

        return cachedPlayLines;
      },
      onFrame: (listener) => { frameListeners.push(listener); },
      selectTurn: (index, extend) => {
        if (disposed || !attached) return;

        void callNative("gpu_terminal_select_turn", { terminalId: id, index, extend })
          .then((text) => { if (!disposed) cachedSelection = text; })
          .catch(logFailureAs("gpu-terminal gpu_terminal_select_turn", undefined));
      },
      paste: (text) => {
        if (disposed || text === "") return;

        if (attached) {
          fireNative("gpu_terminal_paste", { terminalId: id, text });

          return;
        }

        const bytes = encoder.encode(text);

        for (const listener of inputListeners) listener(bytes, true);
      },
      show,
      park,
      focus: () => {
        if (disposed) return;

        sentinel.focus({ preventScroll: true });

        if (attached) fireNative("gpu_terminal_focus", { terminalId: id, focused: true });
      },
      blur: () => {
        if (disposed) return;

        if (document.activeElement === sentinel) sentinel.blur();

        if (attached) fireNative("gpu_terminal_focus", { terminalId: id, focused: false });
      },
      fit,
      redraw: () => { syncRectNow(true); },
      onResize: (listener) => { resizeListeners.push(listener); },
      isAtBottom: () => atBottom,
      scrollPlace: () => {
        if (!disposed && attached && !atBottom && lastScrollPlace === null) {
          void callNative("gpu_terminal_scroll_place", { terminalId: id })
            .then((place) => { if (!disposed) lastScrollPlace = place; })
            .catch(logFailureAs("gpu-terminal gpu_terminal_scroll_place", undefined));
        }

        return lastScrollPlace;
      },
      scrollRange: () => lastScrollRange,
      restoreScroll: (place) => {
        if (disposed) return;

        atBottom = false;
        lastScrollPlace = place;

        if (attached) fireNative("gpu_terminal_restore_scroll", { terminalId: id, place });
      },
      onScroll: (listener) => { scrollListeners.push(listener); },
      onRows: (listener) => { rowsListeners.push(listener); },
      scrollToBottom: () => {
        if (disposed) return;

        atBottom = true;
        lastScrollPlace = null;

        if (attached) fireNative("gpu_terminal_scroll_to_bottom", { terminalId: id });

        for (const listener of scrollListeners) listener();
      },
      dispose: () => {
        if (disposed) return;

        disposed = true;
        lastProposal = null;
        stopMovingLoop();

        if (moveFrame !== null) {
          cancelAnimationFrame(moveFrame);
          moveFrame = null;
        }

        pendingMove = null;

        if (rectFrame !== null) {
          cancelAnimationFrame(rectFrame);
          rectFrame = null;
        }

        clearHostFlag();
        detachObservers();
        stopListeners();

        for (const unlisten of unlisteners.splice(0)) unlisten();

        if (attached) {
          attached = false;
          fireNative("gpu_terminal_detach", { terminalId: id });
        }

        element.remove();
        host = null;
      },
    };
  };
};
