import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { makeEventListener } from "@solid-primitives/event-listener";
import { createEffect, createRoot, getOwner, onCleanup, runWithOwner, untrack, type Owner } from "solid-js";
import { logFailureAs } from "../app/log";
import { layoutMoving } from "../resize/motion";
import { appSettings, followAppAppearance, terminalType } from "../settings/preferences";
import type { EmulatorFactory, ScrollPlace, ScrollRange, Size, ViewRows } from "./emulator";
import { DEFAULT_FONT_SIZE } from "./fontSize";
import { terminalTokens } from "./fonts";
import type { Printed } from "./links";
import type { PlayLine } from "./playLines";
import { terminalThemeFor, type TerminalTheme } from "./theme";
import type { TurnRows } from "./turns";

/** CSS pixels from the window's top-left corner for the native GPU terminal surface. */
export type SurfaceRect = { x: number; y: number; width: number; height: number };

/** 8-bit RGBA colour passed to the native GPU terminal renderer. */
export type Rgba = { r: number; g: number; b: number; a: number };

/** Frozen Wave 1 theme palette struct shared with the `gpu-terminal` Tauri plugin. */
export type ThemePalette = {
  fg: Rgba;
  bg: Rgba;
  cursor: Rgba;
  selectionBg: Rgba;
  selectionFg: Rgba | null;
  ansi: [
    Rgba, Rgba, Rgba, Rgba, Rgba, Rgba, Rgba, Rgba,
    Rgba, Rgba, Rgba, Rgba, Rgba, Rgba, Rgba, Rgba,
  ];
};

/** Serialized screen snapshot returned by `gpu_terminal_serialize`. */
export type SerializedScreen = Size & { data: string };

type FontConfig = { family: string; size: number; lineHeight: number };

type RectState = { rect: SurfaceRect; dpr: number; visible: boolean };

type NativeTurnRow = {
  first: number;
  last: number;
  exit?: number | null;
  cwd?: string | null;
  command?: string | null;
};

type NativeCommandMap = {
  gpu_terminal_attach: { args: { terminalId: string; rect: SurfaceRect; dpr: number }; result: void };
  gpu_terminal_set_rect: { args: { terminalId: string; rect: SurfaceRect; dpr: number; visible: boolean }; result: void };
  gpu_terminal_detach: { args: { terminalId: string }; result: void };
  gpu_terminal_write: { args: { terminalId: string; bytes: number[] }; result: void };
  gpu_terminal_resize: { args: { terminalId: string; cols: number; rows: number }; result: void };
  gpu_terminal_set_theme: { args: { terminalId: string; theme: ThemePalette }; result: void };
  gpu_terminal_set_font: { args: { terminalId: string; family: string; size: number; lineHeight: number }; result: void };
  gpu_terminal_focus: { args: { terminalId: string; focused: boolean }; result: void };
  gpu_terminal_scroll: { args: { terminalId: string; deltaLines: number }; result: void };
  gpu_terminal_scroll_to_bottom: { args: { terminalId: string }; result: void };
  gpu_terminal_find: { args: { terminalId: string; query: string; backwards: boolean }; result: boolean };
  gpu_terminal_selection: { args: { terminalId: string }; result: string };
  gpu_terminal_serialize: { args: { terminalId: string }; result: SerializedScreen };
  gpu_terminal_turns: { args: { terminalId: string }; result: NativeTurnRow[] };
  gpu_terminal_select_turn: { args: { terminalId: string; index: number; extend: boolean }; result: string };
  gpu_terminal_play_lines: { args: { terminalId: string; printed: string[] }; result: PlayLine[] };
  gpu_terminal_reset: { args: { terminalId: string }; result: void };
  gpu_terminal_set_pictures: { args: { terminalId: string; pictures: Record<string, string> | null }; result: void };
  gpu_terminal_paste: { args: { terminalId: string; text: string }; result: void };
  gpu_terminal_scroll_place: { args: { terminalId: string }; result: ScrollPlace | null };
  gpu_terminal_restore_scroll: { args: { terminalId: string; place: ScrollPlace }; result: void };
};

type NativeCommand = keyof NativeCommandMap;

type InputPayload = {
  terminalId?: string;
  terminal_id?: string;
  bytes: number[];
  userInput?: boolean;
  user_input?: boolean;
};

type LinkPayload = {
  terminalId?: string;
  terminal_id?: string;
  kind?: "url" | "path";
  url?: string;
  path?: string;
  line?: number | null;
  printed?: Printed;
};

type FramePayload = {
  terminalId?: string;
  terminal_id?: string;
  selection?: string;
};

type RowsPayload = {
  terminalId?: string;
  terminal_id?: string;
  height: number;
  count: number;
  cursor: number | null;
  cellWidth?: number;
};

type ScrollPayload = {
  terminalId?: string;
  terminal_id?: string;
  isAtBottom?: boolean;
  is_at_bottom?: boolean;
  line?: number | null;
  anchor?: string | null;
  visibleRows?: number;
  visible_rows?: number;
  totalRows?: number;
  total_rows?: number;
};

type FocusPayload = {
  terminalId?: string;
  terminal_id?: string;
  focused: boolean;
};

const PLUGIN = "plugin:gpu-terminal|";

const DEFAULT_SIZE: Size = { cols: 80, rows: 24 };

const FALLBACK_BG: Rgba = { r: 24, g: 24, b: 27, a: 255 };

const FALLBACK_FG: Rgba = { r: 228, g: 228, b: 231, a: 255 };

const FALLBACK_CURSOR: Rgba = { r: 228, g: 228, b: 231, a: 255 };

const FALLBACK_SELECTION: Rgba = { r: 63, g: 63, b: 70, a: 255 };

const encoder = new TextEncoder();

const clampByte = (value: number): number => Math.max(0, Math.min(255, Math.round(value)));

/** Parses CSS hex (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`) or `rgb()`/`rgba()` into 8-bit RGBA. */
export const parseRgba = (raw: string | undefined, fallback: Rgba): Rgba => {
  const text = raw?.trim();

  if (!text) return fallback;

  if (text.startsWith("#")) {
    const hex = text.slice(1);

    if (hex.length === 3 || hex.length === 4) {
      const r = Number.parseInt(hex.charAt(0) + hex.charAt(0), 16);
      const g = Number.parseInt(hex.charAt(1) + hex.charAt(1), 16);
      const b = Number.parseInt(hex.charAt(2) + hex.charAt(2), 16);
      const a = hex.length === 4 ? Number.parseInt(hex.charAt(3) + hex.charAt(3), 16) : 255;

      if (!Number.isNaN(r) && !Number.isNaN(g) && !Number.isNaN(b) && !Number.isNaN(a)) return { r, g, b, a };
    } else if (hex.length === 6 || hex.length === 8) {
      const r = Number.parseInt(hex.slice(0, 2), 16);
      const g = Number.parseInt(hex.slice(2, 4), 16);
      const b = Number.parseInt(hex.slice(4, 6), 16);
      const a = hex.length === 8 ? Number.parseInt(hex.slice(6, 8), 16) : 255;

      if (!Number.isNaN(r) && !Number.isNaN(g) && !Number.isNaN(b) && !Number.isNaN(a)) return { r, g, b, a };
    }

    return fallback;
  }

  const rgb = /^rgba?\(\s*([\d.]+)\s*[,\s]\s*([\d.]+)\s*[,\s]\s*([\d.]+)(?:\s*[,/]\s*([\d.]+%?))?\s*\)$/i.exec(text);

  if (!rgb) return fallback;

  const r = Number.parseFloat(rgb[1] ?? "");
  const g = Number.parseFloat(rgb[2] ?? "");
  const b = Number.parseFloat(rgb[3] ?? "");
  const alphaRaw = rgb[4];
  let a = 255;

  if (alphaRaw !== undefined) {
    const parsedAlpha = Number.parseFloat(alphaRaw);

    a = alphaRaw.endsWith("%") ? parsedAlpha * 2.55 : parsedAlpha * (parsedAlpha <= 1 ? 255 : 1);
  }

  if (Number.isNaN(r) || Number.isNaN(g) || Number.isNaN(b) || Number.isNaN(a)) return fallback;

  return { r: clampByte(r), g: clampByte(g), b: clampByte(b), a: clampByte(a) };
};

/** Converts the App's resolved `TerminalTheme` tokens into the native renderer's `ThemePalette`. */
export const themeToPalette = (theme: TerminalTheme): ThemePalette => {
  const fg = parseRgba(theme.foreground, FALLBACK_FG);
  const bg = parseRgba(theme.background, FALLBACK_BG);
  const cursor = parseRgba(theme.cursor, FALLBACK_CURSOR);
  const selectionBg = parseRgba(theme.selectionBackground, FALLBACK_SELECTION);
  const selectionFg = theme.selectionForeground ? parseRgba(theme.selectionForeground, fg) : null;

  return {
    fg,
    bg,
    cursor,
    selectionBg,
    selectionFg,
    ansi: [
      parseRgba(theme.black, bg),
      parseRgba(theme.red, fg),
      parseRgba(theme.green, fg),
      parseRgba(theme.yellow, fg),
      parseRgba(theme.blue, fg),
      parseRgba(theme.magenta, fg),
      parseRgba(theme.cyan, fg),
      parseRgba(theme.white, fg),
      parseRgba(theme.brightBlack, bg),
      parseRgba(theme.brightRed, fg),
      parseRgba(theme.brightGreen, fg),
      parseRgba(theme.brightYellow, fg),
      parseRgba(theme.brightBlue, fg),
      parseRgba(theme.brightMagenta, fg),
      parseRgba(theme.brightCyan, fg),
      parseRgba(theme.brightWhite, fg),
    ],
  };
};

const matchesTerminal = (payload: { terminalId?: string; terminal_id?: string }, id: string): boolean =>
  (payload.terminalId ?? payload.terminal_id) === id;

const parseLinkPayload = (payload: LinkPayload): Printed | null => {
  if (payload.printed) return payload.printed;

  if (payload.kind === "url" && payload.url !== undefined) return { kind: "url", url: payload.url };

  if (payload.kind === "path" && payload.path !== undefined) {
    return { kind: "path", path: payload.path, line: payload.line ?? null };
  }

  return null;
};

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

const callNative = <K extends NativeCommand>(
  command: K,
  args: NativeCommandMap[K]["args"],
): Promise<NativeCommandMap[K]["result"]> =>
  invoke<NativeCommandMap[K]["result"]>(`${PLUGIN}${command}`, args);

const fireNative = <K extends NativeCommand>(
  command: K,
  args: NativeCommandMap[K]["args"],
): void => {
  void callNative(command, args).catch(logFailureAs(`gpu-terminal ${command}`, undefined));
};

/**
 * Native GPU terminal emulator backed by the `gpu-terminal` Tauri plugin (`libghostty-vt` + `wgpu`).
 * Keeps `.pane-screen` transparent so the native `NSView` behind `WKWebView` shines through while
 * all `Pane.tsx` overlays, focus targets, and `registerKeys` chords stay interactive on top.
 */
export const createNativeGpuEmulators = (): EmulatorFactory => {
  return (initialId) => {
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

    const syncRectNow = (force = false): void => {
      if (disposed || !attached) return;

      const rect = measureRect();
      const dpr = currentDpr();
      const visible = isSurfaceVisible(rect);
      const next: RectState = { rect, dpr, visible };

      if (!force && sameRectState(lastSentRect, next)) return;

      lastSentRect = next;
      fireNative("gpu_terminal_set_rect", { terminalId: id, rect, dpr, visible });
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

    within(() => {
      makeEventListener(window, "resize", scheduleRectSync);
      makeEventListener(element, "pointerdown", () => {
        if (!disposed) {
          sentinel.focus({ preventScroll: true });

          if (attached) fireNative("gpu_terminal_focus", { terminalId: id, focused: true });
        }
      });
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

      const cols = Math.max(2, Math.floor(rect.width / cellWidth));
      const rows = Math.max(1, Math.floor(rect.height / cellHeight));

      if (cols !== currentSize.cols || rows !== currentSize.rows) {
        currentSize = { cols, rows };

        if (attached) fireNative("gpu_terminal_resize", { terminalId: id, cols, rows });

        for (const listener of resizeListeners) listener({ ...currentSize });
      }

      syncRectNow();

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
        fireNative("gpu_terminal_attach", { terminalId: id, rect, dpr });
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
      bind: (next) => {
        id = next;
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
        stopMovingLoop();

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
