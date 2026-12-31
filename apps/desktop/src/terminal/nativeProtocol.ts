
import PQueue from "p-queue";
import { invokeTauri as invoke } from "../app/tauri";
import { logFailureAs } from "../app/log";
import type { ReservedKeys } from "../keys/registry";
import type { ScrollPlace, Size } from "./emulator";
import type { Printed } from "./links";
import type { PlayLine } from "./playLines";
import type { TerminalTheme } from "./theme";

export type SurfaceRect = { x: number; y: number; width: number; height: number };

export type Rgba = { r: number; g: number; b: number; a: number };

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

export type SerializedScreen = Size & { data: string };

export type FontConfig = { family: string; size: number; lineHeight: number };

export const sameFontConfig = (a: FontConfig | null, b: FontConfig): boolean =>
  a !== null && a.family === b.family && a.size === b.size && a.lineHeight === b.lineHeight;

export type RectState = {
  rect: SurfaceRect;
  dpr: number;
  visible: boolean;
  viewportWidth?: number;
  viewportHeight?: number;
};

export type NativeTurnRow = {
  first: number;
  last: number;
  exit?: number | null;
  cwd?: string | null;
  command?: string | null;
};

export type GpuMousePayload = {
  terminalId: string;
  action: "down" | "move" | "up" | "scroll" | "cancel" | "leave";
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
  deltaMode?: number | null;
  wheelEvents?: number;
};

export type NativeCommandMap = {
  gpu_terminal_attach: { args: { terminalId: string; rect: SurfaceRect; dpr: number }; result: void };
  gpu_terminal_set_rect: { args: { terminalId: string; rect: SurfaceRect; dpr: number; visible: boolean; crop?: Size | undefined }; result: Size };
  gpu_terminal_detach: { args: { terminalId: string }; result: void };
  gpu_terminal_write: { args: { terminalId: string; bytes: Uint8Array }; result: void };
  gpu_terminal_resize: { args: { terminalId: string; cols: number; rows: number }; result: void };
  gpu_terminal_set_theme: { args: { terminalId: string; theme: ThemePalette }; result: void };
  gpu_terminal_set_font: { args: { terminalId: string; family: string; size: number; lineHeight: number }; result: void };
  gpu_terminal_focus: { args: { terminalId: string; focused: boolean }; result: void };
  gpu_terminal_mouse: { args: { mouse: GpuMousePayload }; result: void };
  gpu_terminal_scroll: { args: { terminalId: string; deltaLines: number }; result: void };
  gpu_terminal_scroll_to_bottom: { args: { terminalId: string }; result: void };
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
  gpu_terminal_set_reserved_keys: { args: { terminalId: string; keys: ReservedKeys }; result: void };
};

export type NativeCommand = keyof NativeCommandMap;

export const callNativeNow = <K extends NativeCommand>(
  command: K,
  args: NativeCommandMap[K]["args"],
): Promise<NativeCommandMap[K]["result"]> =>
  "bytes" in args
    ? invoke<NativeCommandMap[K]["result"]>(`${PLUGIN}${command}`, args.bytes, { headers: { "terminal-id": encodeURIComponent(args.terminalId) } })
    : invoke<NativeCommandMap[K]["result"]>(`${PLUGIN}${command}`, args);

export type NativeCaller = {
  call: <K extends NativeCommand>(command: K, args: NativeCommandMap[K]["args"]) => Promise<NativeCommandMap[K]["result"]>;
  fire: <K extends NativeCommand>(command: K, args: NativeCommandMap[K]["args"]) => void;
  dropQueuedScrolls: () => void;
};

const isScrollMouseArgs = (args: NativeCommandMap[NativeCommand]["args"]): boolean =>
  "mouse" in args && args.mouse.action === "scroll";

const nativeCommandPriority = <K extends NativeCommand>(
  command: K,
  args: NativeCommandMap[K]["args"],
): number => {
  if (
    command === "gpu_terminal_attach"
    || command === "gpu_terminal_set_theme"
    || command === "gpu_terminal_set_font"
    || command === "gpu_terminal_set_rect"
  ) return 2;

  if (command === "gpu_terminal_play_lines" || (command === "gpu_terminal_mouse" && isScrollMouseArgs(args))) return 0;

  return 1;
};

const isInputCommand = (command: NativeCommand): boolean =>
  command === "gpu_terminal_focus" ||
  command === "gpu_terminal_mouse" ||
  command === "gpu_terminal_scroll" ||
  command === "gpu_terminal_scroll_to_bottom" ||
  command === "gpu_terminal_paste" ||
  command === "gpu_terminal_selection" ||
  command === "gpu_terminal_select_turn";

export const createNativeCaller = (): NativeCaller => {
  const queue = new PQueue({ concurrency: 1 });
  const inputQueue = new PQueue({ concurrency: 1 });
  let scrollEpoch = 0;
  let attachFailed = false;
  let attachPromise: Promise<unknown> | null = null;

  const call: NativeCaller["call"] = (command, args) => {
    const isScroll = command === "gpu_terminal_mouse" && isScrollMouseArgs(args);
    const isInput = isInputCommand(command);
    const epoch = scrollEpoch;
    let resolveAttach: (() => void) | null = null;
    let trackedAttach: Promise<void> | null = null;

    const task = async (): Promise<NativeCommandMap[typeof command]["result"]> => {
      if (isInput && attachPromise) await attachPromise;

      const gated = command !== "gpu_terminal_attach" && command !== "gpu_terminal_detach";

      if ((isScroll && epoch !== scrollEpoch) || (gated && attachFailed)) {
        // SAFETY: a scroll mouse command's result is void, so the dropped task resolves with the value it would have.
        return undefined as NativeCommandMap[typeof command]["result"];
      }

      if (command !== "gpu_terminal_attach") return callNativeNow(command, args);

      try {
        const result = await callNativeNow(command, args);

        attachFailed = false;

        return result;
      } catch (error) {
        attachFailed = true;
        throw error;
      } finally {
        if (attachPromise === trackedAttach) attachPromise = null;

        resolveAttach?.();
      }
    };

    if (isInput) {
      return inputQueue.add(task);
    }

    if (command === "gpu_terminal_attach") {
      trackedAttach = new Promise<void>((resolve) => {
        resolveAttach = resolve;
      });

      attachPromise = trackedAttach;
    }

    return queue.add(task, { priority: nativeCommandPriority(command, args) });
  };

  const fire: NativeCaller["fire"] = (command, args) => {
    void call(command, args).catch(logFailureAs(`gpu-terminal ${command}`, undefined));
  };

  return { call, fire, dropQueuedScrolls: () => { scrollEpoch += 1; } };
};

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

export type HoverSegment = {
  row: number;
  startCol: number;
  endCol: number;
};

export type HoverPayload = {
  terminalId?: string;
  terminal_id?: string;
  segments?: HoverSegment[] | null;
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

export type AppChordPayload = {
  terminalId?: string;
  terminal_id?: string;
  key: string;
  code: string;
  repeat: boolean;
  shift: boolean;
  ctrl: boolean;
  alt: boolean;
  meta: boolean;
};

export const PLUGIN = "plugin:gpu-terminal|";

const FALLBACK_BG: Rgba = { r: 24, g: 24, b: 27, a: 255 };

const FALLBACK_FG: Rgba = { r: 228, g: 228, b: 231, a: 255 };

const FALLBACK_CURSOR: Rgba = { r: 228, g: 228, b: 231, a: 255 };

const FALLBACK_SELECTION: Rgba = { r: 63, g: 63, b: 70, a: 255 };

const clampByte = (value: number): number => Math.max(0, Math.min(255, Math.round(value)));

const parseHexRgba = (hex: string, fallback: Rgba): Rgba => {
  const short = hex.length === 3 || hex.length === 4;
  const full = hex.length === 6 || hex.length === 8;

  if (!short && !full) return fallback;

  const step = short ? 1 : 2;

  const part = (index: number) => {
    const slice = hex.slice(index * step, (index + 1) * step);

    return Number.parseInt(short ? slice + slice : slice, 16);
  };

  const r = part(0);
  const g = part(1);
  const b = part(2);
  const a = hex.length === 4 || hex.length === 8 ? part(3) : 255;

  return [r, g, b, a].some(Number.isNaN) ? fallback : { r, g, b, a };
};

const parseRgbFunc = (text: string, fallback: Rgba): Rgba => {
  const rgb = /^rgba?\(\s*([\d.]+)\s*[,\s]\s*([\d.]+)\s*[,\s]\s*([\d.]+)(?:\s*[,/]\s*([\d.]+%?))?\s*\)$/i.exec(text);

  if (!rgb) return fallback;

  const r = Number.parseFloat(rgb[1] ?? "");
  const g = Number.parseFloat(rgb[2] ?? "");
  const b = Number.parseFloat(rgb[3] ?? "");
  const alphaRaw = rgb[4];
  const parsedAlpha = alphaRaw === undefined ? 255 : Number.parseFloat(alphaRaw);

  const a = alphaRaw === undefined
    ? 255
    : alphaRaw.endsWith("%") ? parsedAlpha * 2.55 : parsedAlpha * (parsedAlpha <= 1 ? 255 : 1);

  if ([r, g, b, a].some(Number.isNaN)) return fallback;

  return { r: clampByte(r), g: clampByte(g), b: clampByte(b), a: clampByte(a) };
};

export const parseRgba = (raw: string | undefined, fallback: Rgba): Rgba => {
  const text = raw?.trim();

  if (!text) return fallback;

  return text.startsWith("#") ? parseHexRgba(text.slice(1), fallback) : parseRgbFunc(text, fallback);
};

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

export const ZERO_RECT: SurfaceRect = { x: 0, y: 0, width: 0, height: 0 };

const liveSurfaceIds = new Set<string>();

let surfaceSeq = 0;

export const allocateSurfaceId = (baseId: string, scope: string | undefined): string => {
  const base = scope ? `${scope}::${baseId}` : baseId;
  let candidate = base;

  while (liveSurfaceIds.has(candidate)) {
    surfaceSeq += 1;
    candidate = `${base}#${surfaceSeq}`;
  }

  liveSurfaceIds.add(candidate);

  return candidate;
};

export const releaseSurfaceId = (surfaceId: string): void => {
  liveSurfaceIds.delete(surfaceId);
};

export const parseLinkPayload = (payload: LinkPayload): Printed | null => {
  if (payload.printed) return payload.printed;

  if (payload.kind === "url" && payload.url !== undefined) return { kind: "url", url: payload.url };

  if (payload.kind === "path" && payload.path !== undefined) {
    return { kind: "path", path: payload.path, line: payload.line ?? null };
  }

  return null;
};
