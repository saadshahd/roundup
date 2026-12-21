import { logFailureAs } from "../app/log";
import { copy } from "./copy";
import type { ScrollPlace, ScrollRange, Size, ViewRows } from "./emulator";
import type { PlayLine } from "./playLines";
import type { TurnRows } from "./turns";
import type { NativeCommand, NativeCommandMap, SerializedScreen } from "./nativeProtocol";

const encoder = new TextEncoder();

export type NativeQueryHost = {
  surfaceId: string;
  disposed: boolean;
  attached: boolean;
  currentSize: Size;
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
  surfaceInput: { cancelScroll: () => void };
  readonly caller: {
    call: <K extends NativeCommand>(command: K, args: NativeCommandMap[K]["args"]) => Promise<NativeCommandMap[K]["result"]>;
    fire: <K extends NativeCommand>(command: K, args: NativeCommandMap[K]["args"]) => void;
    dropQueuedScrolls: () => void;
  };
  readonly inputListeners: ((bytes: Uint8Array, userInput?: boolean) => void)[];
  readonly scrollListeners: (() => void)[];
  readonly frameListeners: (() => void)[];
  readonly rowsListeners: ((rows: ViewRows) => void)[];
};

const createPlayLinesQuery = (state: NativeQueryHost) => {
  let inFlight = false;
  let pending: { key: string; printed: string[] } | null = null;

  const run = (key: string, printed: string[]): void => {
    inFlight = true;
    void state.caller.call("gpu_terminal_play_lines", { terminalId: state.surfaceId, printed })
      .then((matches) => {
        if (!state.disposed && Array.isArray(matches)) {
          state.cachedPlayLines = matches;

          for (const listener of state.frameListeners) listener();
        }
      })
      .catch((error) => {
        if (state.lastPlayKey === key) state.lastPlayKey = "";

        logFailureAs(copy.gpuTerminalLog("gpu_terminal_play_lines"), undefined)(error);
      })
      .finally(() => {
        inFlight = false;

        if (state.disposed) {
          pending = null;

          return;
        }

        const next = pending;

        pending = null;

        if (next) run(next.key, next.printed);
      });
  };

  return (printed: readonly string[]): PlayLine[] => {
    if (printed.length === 0) {
      pending = null;
      state.cachedPlayLines = [];
      state.lastPlayKey = "";

      return [];
    }

    if (state.disposed) return state.cachedPlayLines;

    const key = `${printed.length}:${printed.join("\0")}`;

    if (key !== state.lastPlayKey) {
      state.lastPlayKey = key;

      if (inFlight) pending = { key, printed: [...printed] };
      else run(key, [...printed]);
    }

    return state.cachedPlayLines;
  };
};

export const buildNativeQueryMethods = (state: NativeQueryHost) => ({
  serialize: (): SerializedScreen => {
    if (!state.disposed) {
      void state.caller.call("gpu_terminal_serialize", { terminalId: state.surfaceId })
        .then((screen) => { if (!state.disposed && screen) state.cachedSerialized = screen; })
        .catch(logFailureAs(copy.gpuTerminalLog("gpu_terminal_serialize"), undefined));
    }

    return state.cachedSerialized ?? { ...state.currentSize, data: "" };
  },
  selection: (): string => {
    if (!state.disposed) {
      void state.caller.call("gpu_terminal_selection", { terminalId: state.surfaceId })
        .then((text) => { if (!state.disposed) state.cachedSelection = text; })
        .catch(logFailureAs(copy.gpuTerminalLog("gpu_terminal_selection"), undefined));
    }

    return state.cachedSelection;
  },
  find: (query: string, backwards = false): boolean => {
    if (query === "") return false;

    if (!state.disposed) {
      void state.caller.call("gpu_terminal_find", { terminalId: state.surfaceId, query, backwards })
        .then((matched) => {
          if (!state.disposed) {
            state.lastFindQuery = query;
            state.lastFindMatched = matched;
          }
        })
        .catch(logFailureAs(copy.gpuTerminalLog("gpu_terminal_find"), undefined));
    }

    return state.lastFindQuery === query ? state.lastFindMatched : true;
  },
  turns: (): TurnRows[] => {
    if (!state.disposed) {
      void state.caller.call("gpu_terminal_turns", { terminalId: state.surfaceId })
        .then((rows) => {
          if (!state.disposed && Array.isArray(rows)) {
            state.cachedTurns = rows.map(row => ({
              first: row.first,
              last: row.last,
              exit: row.exit ?? null,
              cwd: row.cwd ?? null,
              command: row.command ?? null,
            }));
          }
        })
        .catch(logFailureAs(copy.gpuTerminalLog("gpu_terminal_turns"), undefined));
    }

    return state.cachedTurns;
  },
  playLines: createPlayLinesQuery(state),
  selectTurn: (index: number, extend: boolean): void => {
    if (state.disposed || !state.attached) return;

    void state.caller.call("gpu_terminal_select_turn", { terminalId: state.surfaceId, index, extend })
      .then((text) => { if (!state.disposed) state.cachedSelection = text; })
      .catch(logFailureAs(copy.gpuTerminalLog("gpu_terminal_select_turn"), undefined));
  },
  paste: (text: string): void => {
    if (state.disposed || text === "") return;

    if (state.attached) {
      state.caller.fire("gpu_terminal_paste", { terminalId: state.surfaceId, text });

      return;
    }

    const bytes = encoder.encode(text);

    for (const listener of state.inputListeners) listener(bytes, true);
  },
});

export const buildNativeScrollMethods = (state: NativeQueryHost) => ({
  jumpOnReturn: true,
  parsesOffThread: true,
  isAtBottom: () => state.atBottom,
  scrollPlace: (): ScrollPlace | null => {
    if (!state.disposed && state.attached && !state.atBottom && state.lastScrollPlace === null) {
      void state.caller.call("gpu_terminal_scroll_place", { terminalId: state.surfaceId })
        .then((place) => { if (!state.disposed) state.lastScrollPlace = place; })
        .catch(logFailureAs(copy.gpuTerminalLog("gpu_terminal_scroll_place"), undefined));
    }

    return state.lastScrollPlace;
  },
  scrollRange: () => state.lastScrollRange,
  restoreScroll: (place: ScrollPlace) => {
    if (state.disposed) return;

    state.surfaceInput.cancelScroll();
    state.atBottom = false;
    state.lastScrollPlace = place;

    if (state.attached) state.caller.fire("gpu_terminal_restore_scroll", { terminalId: state.surfaceId, place });
  },
  onScroll: (listener: () => void) => { state.scrollListeners.push(listener); },
  onRows: (listener: (rows: ViewRows) => void) => { state.rowsListeners.push(listener); },
  scrollToBottom: () => {
    if (state.disposed) return;

    state.surfaceInput.cancelScroll();
    state.caller.dropQueuedScrolls();
    state.atBottom = true;
    state.lastScrollPlace = null;

    if (state.attached) state.caller.fire("gpu_terminal_scroll_to_bottom", { terminalId: state.surfaceId });

    for (const listener of state.scrollListeners) listener();
  },
});
