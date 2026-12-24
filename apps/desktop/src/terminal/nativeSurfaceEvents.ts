import { listenTauri as listen, type UnlistenFn } from "../app/tauri";
import type { ScrollPlace, ScrollRange, ViewRows } from "./emulator";
import type { Printed } from "./links";
import { matchesTerminal, parseLinkPayload, type AppChordPayload, type FocusPayload, type FramePayload, type HoverPayload, type HoverSegment, type InputPayload, type LinkPayload, type RowsPayload, type ScrollPayload } from "./nativeProtocol";

export type NativeSurfaceEventHandlers = {
  id: () => string;
  isDisposed: () => boolean;
  sentinel: HTMLElement;
  unlisteners: UnlistenFn[];
  onInput: (bytes: Uint8Array, userInput: boolean) => void;
  onLink: (printed: Printed) => void;
  onHover: (segments: HoverSegment[] | null) => void;
  onFrame: (selection: string | undefined) => void;
  onRows: (rows: Omit<ViewRows, "cellWidth">, cellWidth: number | undefined) => void;
  onScroll: (atBottom: boolean, place: ScrollPlace | null, range: ScrollRange | null) => void;
  onFocus: (focused: boolean) => void;
};

export const subscribeNativeSurfaceEvents = async (handlers: NativeSurfaceEventHandlers): Promise<void> => {
  const registrations: Promise<UnlistenFn>[] = [
    listen<InputPayload>("gpu-terminal:input", ({ payload }) => {
      if (handlers.isDisposed() || !matchesTerminal(payload, handlers.id())) return;

      const bytes = Uint8Array.from(payload.bytes ?? []);
      const userInput = payload.userInput ?? payload.user_input ?? true;

      handlers.onInput(bytes, userInput);
    }),
    listen<LinkPayload>("gpu-terminal:link", ({ payload }) => {
      if (handlers.isDisposed() || !matchesTerminal(payload, handlers.id())) return;

      const printed = parseLinkPayload(payload);

      if (printed) handlers.onLink(printed);
    }),
    listen<HoverPayload>("gpu-terminal:hover", ({ payload }) => {
      if (handlers.isDisposed() || !matchesTerminal(payload, handlers.id())) return;

      handlers.onHover(payload.segments ?? null);
    }),
    listen<FramePayload>("gpu-terminal:frame", ({ payload }) => {
      if (handlers.isDisposed() || !matchesTerminal(payload, handlers.id())) return;

      handlers.onFrame(payload.selection);
    }),
    listen<RowsPayload>("gpu-terminal:rows", ({ payload }) => {
      if (handlers.isDisposed() || !matchesTerminal(payload, handlers.id())) return;

      const rows = { height: payload.height, count: payload.count, cursor: payload.cursor ?? null };

      handlers.onRows(rows, payload.cellWidth);
    }),
    listen<ScrollPayload>("gpu-terminal:scroll", ({ payload }) => {
      if (handlers.isDisposed() || !matchesTerminal(payload, handlers.id())) return;

      const nextAtBottom = payload.isAtBottom ?? payload.is_at_bottom ?? true;
      const place = nextAtBottom ? null : { line: payload.line ?? 0, anchor: payload.anchor ?? "" };
      const visibleRows = payload.visibleRows ?? payload.visible_rows;
      const totalRows = payload.totalRows ?? payload.total_rows;
      const range = visibleRows !== undefined && totalRows !== undefined ? { visibleRows, totalRows } : null;

      handlers.onScroll(nextAtBottom, place, range);
    }),
    listen<FocusPayload>("gpu-terminal:focus", ({ payload }) => {
      if (handlers.isDisposed() || !matchesTerminal(payload, handlers.id())) return;

      handlers.onFocus(payload.focused);
    }),
    listen<AppChordPayload>("gpu-terminal:app-chord", ({ payload }) => {
      if (handlers.isDisposed() || !matchesTerminal(payload, handlers.id())) return;

      handlers.sentinel.dispatchEvent(new KeyboardEvent("keydown", {
        key: payload.key,
        code: payload.code,
        repeat: payload.repeat,
        shiftKey: payload.shift,
        ctrlKey: payload.ctrl,
        altKey: payload.alt,
        metaKey: payload.meta,
        bubbles: true,
        cancelable: true,
      }));
    }),
  ];

  const settled = await Promise.allSettled(registrations);

  for (const result of settled) {
    if (result.status !== "fulfilled") continue;

    if (handlers.isDisposed()) result.value();
    else handlers.unlisteners.push(result.value);
  }
};
