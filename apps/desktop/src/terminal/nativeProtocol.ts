//! The `gpu-terminal` Tauri IPC protocol: command and event payloads, the plugin prefix,
//! and the palette conversion the native renderer reads.

import type { ScrollPlace, Size } from "./emulator";
import type { Printed } from "./links";
import type { PlayLine } from "./playLines";
import type { TerminalTheme } from "./theme";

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

export type FontConfig = { family: string; size: number; lineHeight: number };

export type RectState = { rect: SurfaceRect; dpr: number; visible: boolean };

export type NativeTurnRow = {
  first: number;
  last: number;
  exit?: number | null;
  cwd?: string | null;
  command?: string | null;
};

export type NativeCommandMap = {
  gpu_terminal_attach: { args: { terminalId: string; rect: SurfaceRect; dpr: number }; result: void };
  gpu_terminal_set_rect: { args: { terminalId: string; rect: SurfaceRect; dpr: number; visible: boolean }; result: Size };
  gpu_terminal_detach: { args: { terminalId: string }; result: void };
  gpu_terminal_write: { args: { terminalId: string; bytes: number[] }; result: void };
  gpu_terminal_resize: { args: { terminalId: string; cols: number; rows: number }; result: void };
  gpu_terminal_set_theme: { args: { terminalId: string; theme: ThemePalette }; result: void };
  gpu_terminal_set_font: { args: { terminalId: string; family: string; size: number; lineHeight: number }; result: void };
  gpu_terminal_focus: { args: { terminalId: string; focused: boolean }; result: void };
  gpu_terminal_mouse: {
    args: {
      terminalId: string;
      action: "down" | "move" | "up" | "scroll";
      button: number | null;
      clickCount: number | null;
      x: number;
      y: number;
      shift: boolean;
      control: boolean;
      option: boolean;
      command: boolean;
      deltaX: number | null;
      deltaY: number | null;
      precise: boolean | null;
    };
    result: void;
  };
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

export type NativeCommand = keyof NativeCommandMap;

export type InputPayload = {
  terminalId?: string;
  terminal_id?: string;
  bytes: number[];
  userInput?: boolean;
  user_input?: boolean;
};

export type LinkPayload = {
  terminalId?: string;
  terminal_id?: string;
  kind?: "url" | "path";
  url?: string;
  path?: string;
  line?: number | null;
  printed?: Printed;
};

export type FramePayload = {
  terminalId?: string;
  terminal_id?: string;
  selection?: string;
};

export type RowsPayload = {
  terminalId?: string;
  terminal_id?: string;
  height: number;
  count: number;
  cursor: number | null;
  cellWidth?: number;
};

export type ScrollPayload = {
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

export type FocusPayload = {
  terminalId?: string;
  terminal_id?: string;
  focused: boolean;
};

export const PLUGIN = "plugin:gpu-terminal|";

const FALLBACK_BG: Rgba = { r: 24, g: 24, b: 27, a: 255 };

const FALLBACK_FG: Rgba = { r: 228, g: 228, b: 231, a: 255 };

const FALLBACK_CURSOR: Rgba = { r: 228, g: 228, b: 231, a: 255 };

const FALLBACK_SELECTION: Rgba = { r: 63, g: 63, b: 70, a: 255 };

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

export const matchesTerminal = (payload: { terminalId?: string; terminal_id?: string }, id: string): boolean =>
  (payload.terminalId ?? payload.terminal_id) === id;

export const parseLinkPayload = (payload: LinkPayload): Printed | null => {
  if (payload.printed) return payload.printed;

  if (payload.kind === "url" && payload.url !== undefined) return { kind: "url", url: payload.url };

  if (payload.kind === "path" && payload.path !== undefined) {
    return { kind: "path", path: payload.path, line: payload.line ?? null };
  }

  return null;
};
