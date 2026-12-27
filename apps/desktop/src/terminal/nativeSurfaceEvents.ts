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
  onHover: (segments: HoverSegment[] | null, printed: Printed | null) => void;
  onFrame: (selection: string, drawnWrites: number | undefined, cursorKeys: boolean) => void;
  onRows: (rows: Omit<ViewRows, "cellWidth">, cellWidth: number | undefined) => void;
  onScroll: (atBottom: boolean, place: ScrollPlace | null, range: ScrollRange | null) => void;
  onFocus: (focused: boolean) => void;
  onLost: () => void;
};

type Addressed = { terminalId?: string; terminal_id?: string };

const channel = <Payload extends Addressed>(
  name: string,
  deliver: (handlers: NativeSurfaceEventHandlers, payload: Payload) => void,
) => {
  const subscribers = new Set<NativeSurfaceEventHandlers>();
  let registration: Promise<UnlistenFn> | null = null;

  const dispatch = (payload: Payload): void => {
    for (const handlers of subscribers) {
      if (handlers.isDisposed() || !matchesTerminal(payload, handlers.id())) continue;

      try {
        deliver(handlers, payload);
      } catch (error) {
        reportError(error);
      }
    }
  };

  return async (handlers: NativeSurfaceEventHandlers): Promise<UnlistenFn> => {
    subscribers.add(handlers);
    const shared = (registration ??= listen<Payload>(name, ({ payload }) => dispatch(payload)));

    try {
      const unlisten = await shared;

      return () => {
        if (!subscribers.delete(handlers) || subscribers.size > 0 || registration !== shared) return;

        registration = null;
        unlisten();
      };
    } catch (error) {
      subscribers.delete(handlers);

      if (registration === shared) registration = null;

      throw error;
    }
  };
};

const channels = [
  channel<InputPayload>("gpu-terminal:input", (handlers, payload) => {
    const bytes = Uint8Array.from(payload.bytes ?? []);
    const userInput = payload.userInput ?? payload.user_input ?? true;

    handlers.onInput(bytes, userInput);
  }),
  channel<LinkPayload>("gpu-terminal:link", (handlers, payload) => {
    const printed = parseLinkPayload(payload);

    if (printed) handlers.onLink(printed);
  }),
  channel<HoverPayload>("gpu-terminal:hover", (handlers, payload) => {
    handlers.onHover(payload.segments ?? null, payload.printed ?? null);
  }),
  channel<FramePayload>("gpu-terminal:frame", (handlers, payload) => {
    handlers.onFrame(payload.selection ?? "", payload.drawnWrites, payload.cursorKeys ?? false);
  }),
  channel<RowsPayload>("gpu-terminal:rows", (handlers, payload) => {
    const rows = { height: payload.height, count: payload.count, cursor: payload.cursor ?? null };

    handlers.onRows(rows, payload.cellWidth);
  }),
  channel<ScrollPayload>("gpu-terminal:scroll", (handlers, payload) => {
    const nextAtBottom = payload.isAtBottom ?? payload.is_at_bottom ?? true;
    const place = nextAtBottom ? null : { line: payload.line ?? 0, anchor: payload.anchor ?? "" };
    const visibleRows = payload.visibleRows ?? payload.visible_rows;
    const totalRows = payload.totalRows ?? payload.total_rows;
    const range = visibleRows !== undefined && totalRows !== undefined ? { visibleRows, totalRows } : null;

    handlers.onScroll(nextAtBottom, place, range);
  }),
  channel<Addressed>("gpu-terminal:lost", (handlers) => {
    handlers.onLost();
  }),
  channel<FocusPayload>("gpu-terminal:focus", (handlers, payload) => {
    handlers.onFocus(payload.focused);
  }),
  channel<AppChordPayload>("gpu-terminal:app-chord", (handlers, payload) => {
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

export const subscribeNativeSurfaceEvents = async (handlers: NativeSurfaceEventHandlers): Promise<void> => {
  const settled = await Promise.allSettled(channels.map((join) => join(handlers)));

  for (const result of settled) {
    if (result.status !== "fulfilled") continue;

    if (handlers.isDisposed()) result.value();
    else handlers.unlisteners.push(result.value);
  }
};
