import { copy as appCopy } from "./copy";
import { makeEventListener } from "@solid-primitives/event-listener";
import { createRelease, HIDDEN_RELEASE_MS } from "./release";
import { createEffect, createRoot, createSignal, getOwner, onCleanup, runWithOwner, useContext, type Accessor, type Owner } from "solid-js";
import { WritingContext } from "../state/writing";
import type { ConnectedProject } from "../state/connectedProject";
import { createClipboard } from "./clipboard";
import { createFailures } from "./failures";
import { createPrepare } from "./prepare";
import { indentOf } from "./engineIndent";
import { createWatches } from "./watch";
import { createLinkProbe, createOpener } from "./open";
import type { LinkProbe } from "./linkGestures";
import { createTyping } from "./typing";
import { createRailFlags, createRailHandles } from "./railFlags";
import { IndexMap, PRESENT, VIEWED } from "./handles";
import { createPump, createStream } from "./stream";
import type { Stream } from "./stream";
import type { Emulator, EmulatorFactory, ScrollPlace, Size, TerminalPreparation, ViewRows } from "./emulator";
import { isDoor } from "../state/doorNode";
import { logFailureAs } from "../app/log";
import { refusedForNoId } from "./callId";
import { readOnlyIn } from "./ReadOnlyMark";

export type Screens = {
  prepare(host: HTMLElement, settled?: () => boolean, signal?: AbortSignal): Promise<TerminalPreparation>;
  emulatorFor(id: string): Emulator;
  show(id: string, host: HTMLElement, focus?: boolean): Size;
  hide(id: string): void;
  redraw(): void;
  resize(id: string, size: Size, changedOnly?: boolean): void;
  setFontSize(size: number): void;
  isAtBottom(id: string): boolean;
  rows(id: string | null): ViewRows | null;
  returnToBottom(id: string): void;
  copy(id: string): Promise<void>;
  paste(id: string, event: Pick<ClipboardEvent, "clipboardData">): Promise<void>;
  exited(id: string): boolean;
  unseen(id: string): boolean;
  viewing(id: string, on: boolean): void;
  viewedInBubble(id: string): boolean;
  pasteDropped(id: string, paths: string[]): void;
  failure(id: string | null): string | null;
  retry(id: string | null): (() => void) | null;
  dismiss(id: string | null): void;
  dispose(): void;
};

export { HIDDEN_RELEASE_MS };

export const MAX_LIVE_EMULATORS = 3;

type View = { atBottom: Accessor<boolean>; setAtBottom: (value: boolean) => void; rows: Accessor<ViewRows | null>; setRows: (rows: ViewRows | null) => void; scroll: ScrollPlace | null };

type Holder = {
  ready: boolean;
  incarnation: string | undefined;
  emulator: Emulator;
  host: HTMLElement | null;
  stopClipboard: (() => void) | null;
  stopWatching: (() => void) | null;
  focused: boolean;
  atBottom: Accessor<boolean>;
  rows: Accessor<ViewRows | null>;
  returnToBottom: () => void;
  stream: Stream | null;
  complete: boolean;
  shownAt: number;
  releaseTimer: ReturnType<typeof setTimeout> | null;
  shownSize: Size | null;
  resizeSize: Size | null;
  scrollPlace: () => ScrollPlace | null;
  syncScroll: () => void;
  restoringScroll: boolean;
  restoreToken: number;
};

const trackFocus = (holder: { focused: boolean; emulator: Emulator }, host: HTMLElement, id: string, owner: Owner | null, stopClipboard: () => void): (() => void) => {
  holder.focused = holder.emulator.isFocused?.() === true;

  const stopFocus = runWithOwner(owner, () => createRoot(dispose => {
    makeEventListener(host, "focusin", (event: FocusEvent) => {
      const target = event.target;

      holder.focused = target instanceof HTMLElement && target.closest<HTMLElement>("[data-terminal]")?.dataset.terminal === id
        && !target.closest("[hidden], [inert]");
    });
    makeEventListener(host, "focusout", (event: FocusEvent) => {
      if (event.relatedTarget === null && holder.emulator.isFocused?.()) return;

      holder.focused = false;
    });

    return dispose;
  }));

  return () => { holder.focused = false; stopClipboard(); stopFocus?.(); };
};

const newView = (): View => {
  const [atBottom, setAtBottom] = createSignal(true, { ownedWrite: true });
  const [rows, setRows] = createSignal<ViewRows | null>(null, { ownedWrite: true });

  return { atBottom, setAtBottom, rows, setRows, scroll: null };
};

const discardWhenGone = (present: (id: string) => boolean, exited: (id: string) => boolean, id: string, holder: { current: () => boolean; shown: () => boolean }, discard: (id: string, forget: boolean) => void): void => {
  let seen = false;

  createEffect(() => ({ here: present(id), gone: exited(id) }), ({ here, gone }) => {
    if (here) seen = true;

    if (!holder.current()) return;

    if (seen && !here) discard(id, true);
    else if (gone && !holder.shown()) discard(id, true);
  });
};

const oldestHidden = (holders: IndexMap<Holder>, except: string): string | null => {
  let oldest: [string, Holder] | null = null;

  for (const entry of holders) if (!entry[1].host && entry[0] !== except && (!oldest || entry[1].shownAt < oldest[1].shownAt)) oldest = entry;

  return oldest?.[0] ?? null;
};

const focusedIn = (host: HTMLElement | null | undefined, id: string): boolean => {
  const active = document.activeElement;

  return !!host?.isConnected && active instanceof HTMLElement
    && host.contains(active) && active.closest<HTMLElement>("[data-terminal]")?.dataset.terminal === id
    && !active.closest("[hidden], [inert]") && getComputedStyle(active).visibility !== "hidden";
};

const viewFor = (views: IndexMap<View>, id: string): View => {
  const view = views.get(id) ?? newView();

  views.set(id, view);

  return view;
};

const resetView = (view: View | undefined): void => {
  if (!view) return;

  view.scroll = null;
  view.setAtBottom(true);
};

const bindScroll = (holder: Holder, view: View): void => {
  const { emulator } = holder;

  holder.syncScroll = () => {
    const atBottomNow = emulator.isAtBottom();

    view.setAtBottom(atBottomNow);
    view.scroll = atBottomNow ? null : (emulator.scrollPlace?.() ?? view.scroll);
  };

  holder.returnToBottom = () => {
    holder.restoreToken += 1;
    holder.restoringScroll = false;
    resetView(view);
    emulator.scrollToBottom();
  };

  emulator.onScroll(() => {
    if (holder.restoringScroll || (!holder.complete && view.scroll !== null)) return;

    holder.syncScroll();
  });
};

const isHolderFocused = (holder: Holder | undefined, id: string): boolean => !!holder && (
  focusedIn(holder.host, id)
  || (!!holder.host?.isConnected && !holder.host.closest("[hidden], [inert]") && holder.emulator.isFocused?.() === true)
);

const bindHolderEvents = (
  holder: Holder,
  id: string,
  view: View,
  setRows: (next: ViewRows) => void,
  open: (id: string, printed: Parameters<Parameters<Emulator["onLink"]>[0]>[0]) => Promise<void>,
  probe: LinkProbe,
  onInput: (bytes: Uint8Array, userInput?: boolean) => void,
): void => {
  const { emulator } = holder;

  bindScroll(holder, view);
  emulator.onLink((printed) => void open(id, printed), probe);
  emulator.onRows?.(next => setRows(next));
  emulator.onFocusChange?.((focused) => { if (holder.host) holder.focused = focused; });
  emulator.onInput(onInput);
};

const canResizeHolder = (holder: Holder | undefined, size: Size, changedOnly: boolean): boolean => {
  if (holder && (!holder.ready || holder.emulator.isFitted?.() === false)) return false;

  return !(changedOnly && holder?.resizeSize?.cols === size.cols && holder.resizeSize.rows === size.rows);
};

const canAcknowledge = (holder: Holder): boolean =>
  !!holder.stream && holder.complete && holder.stream.after !== null && !holder.stream.lost;

const evictOldestHidden = (holders: IndexMap<Holder>, except: string, discard: (id: string, forget: boolean) => void): void => {
  for (let oldest = oldestHidden(holders, except); holders.size > MAX_LIVE_EMULATORS && oldest; oldest = oldestHidden(holders, except)) discard(oldest, false);
};

export const createScreens = (connected: ConnectedProject, createEmulator: EmulatorFactory, openObject?: (url: string, surface: string) => void): Screens => {
  const { app, rail, daemonExit } = connected;
  const emulatorOwner = getOwner(), writing = emulatorOwner ? useContext(WritingContext) : null;

  const railHandles = createRailHandles(rail), { handles } = railHandles;

  const holders = new IndexMap<Holder>(handles);
  const shownTo = new IndexMap<number>(handles);
  const views = new IndexMap<View>(handles);
  let shows = 0, fontSize: number | null = null;
  const failures = createFailures();
  const attempt = failures.attempt;
  const open = createOpener(connected, failures, openObject);
  let disposed = false;

  const { exited, present } = createRailFlags(rail, railHandles, holders);

  const watches = createWatches({ connected, exited, streaming: (id) => !!holders.get(id)?.stream, shownTo, disposed: () => disposed });

  const resize = (id: string, size: Size, changedOnly = true): void => {
    const holder = holders.get(id);

    if (disposed || !canResizeHolder(holder, size, changedOnly)) return;

    if (holder) holder.shownSize = size;

    if (exited(id) || daemonExit() !== null || readOnlyIn(rail.nodes, id)) return;

    if (holder) holder.resizeSize = size;

    void attempt(id, app.rpc("terminal.resize", { id, ...size }), false).then((delivered) => { if (!delivered && holder?.resizeSize === size) holder.resizeSize = null; });
  };

  const reflow = (id: string, holder: Holder): void => {
    if (disposed || !holder.ready || !holder.shownSize || holder.emulator.isFitted?.() === false) return;

    if (holder.resizeSize?.cols === holder.shownSize.cols && holder.resizeSize.rows === holder.shownSize.rows) return;

    resize(id, holder.emulator.fit());
  };

  const pump = createPump({ connected, failures, watches, handles, shownTo, exited, acknowledge: (agentId) => connected.held.acknowledge(agentId), reflow });

  const { release, discard: discardHolder, scheduleRelease } = createRelease({ shownTo, exited, disposed: () => disposed, holders, reconcile: () => watches.reconcile(), forgetView: (id) => resetView(views.get(id)) });

  const discard = (id: string, forget: boolean): void => {
    discardHolder(id, forget);

    if (forget && !handles.flag(id, PRESENT)) handles.drop(id);
  };

  const isFocused = (id: string): boolean => !disposed && isHolderFocused(holders.get(id), id);

  const staleHolder = (id: string, holder: Holder): boolean => {
    const current = rail.terminals().find(terminal => terminal.id === id)?.incarnation;

    if (holder.incarnation === undefined) {
      holder.incarnation = current;

      return false;
    }

    return current !== holder.incarnation;
  };

  const holderFor = (id: string, prepared?: Emulator): Holder => {
    let known = holders.get(id);

    if (known && !prepared && rail.terminals().length > 0 && staleHolder(id, known)) {
      discard(id, true);
      known = undefined;
    }

    if (known) return known;

    const emulator = prepared ?? runWithOwner(emulatorOwner, () => createEmulator(id, (text) => clipboard.program(id, text)));

    const view = viewFor(views, id);
    const { atBottom, rows, setRows } = view;

    if (fontSize !== null) emulator.setFontSize(fontSize);

    const sendable = (): boolean => holders.get(id) === holder && !rail.terminalsSettling() && !staleHolder(id, holder);

    const type = createTyping(emulator, (data) => refusedForNoId("terminal.write", id) || !sendable() ? Promise.resolve(false) : attempt(id, app.rpc("terminal.write", { id, data }), true));

    const holder: Holder = {
      host: null, emulator, ready: !emulator.ready, focused: false, incarnation: rail.terminals().find(terminal => terminal.id === id)?.incarnation, stopClipboard: null, stopWatching: null, atBottom, rows, returnToBottom: () => {}, stream: null, complete: false, shownAt: 0, releaseTimer: null, shownSize: null, resizeSize: null,
      scrollPlace: () => view.scroll, syncScroll: () => {}, restoringScroll: false, restoreToken: 0,
    };

    bindHolderEvents(holder, id, view, setRows, open, createLinkProbe(connected, id), (bytes, userInput = true) => {
      if ((userInput && !holders.get(id)?.focused) || exited(id) || daemonExit() !== null || readOnlyIn(rail.nodes, id) || !sendable()) return;

      if (userInput) { holder.returnToBottom(); writing?.typed(bytes); }

      type(bytes);
    });

    holders.set(id, holder);
    scheduleRelease(id, holder);

    if (emulatorOwner) holder.stopWatching = runWithOwner(emulatorOwner, () => createRoot(dispose => {
      discardWhenGone(present, exited, id, { current: () => holders.get(id) === holder, shown: () => holder.host !== null }, discard);

      return dispose;
    })) ?? null;
    emulator.onResize?.((size) => {
      if (holder.stream) resize(id, size);
    });

    void emulator.ready?.then(() => {
      if (disposed) return;

      holder.ready = true;

      if (holder.shownSize && holder.stream) resize(id, holder.emulator.fit());
    }).catch(logFailureAs(appCopy.emulatorReadyLog, undefined));

    return holder;
  };

  const emulatorFor = (id: string): Emulator => holderFor(id).emulator;
  const clipboard = createClipboard({ connected, failures, emulatorFor, exited, isFocused });

  const show = (id: string, host: HTMLElement, focus?: boolean): Size => {
    const holder = holderFor(id);

    evictOldestHidden(holders, id, discard);

    const agent = rail.nodes.find(node => isDoor(node) && node.terminal_id === id);

    if (holder.releaseTimer) clearTimeout(holder.releaseTimer);

    holder.releaseTimer = null;
    holder.shownAt = ++shows;
    holder.stopClipboard?.();
    holder.host = host;
    holder.stopClipboard = trackFocus(holder, host, id, emulatorOwner, clipboard.listen(id, host));

    if (!holder.stream) holder.emulator.setRestoring?.(true);

    const size = holder.emulator.show(host, focus, indentOf(agent && isDoor(agent) ? agent.engine : null));

    holder.shownSize = size;

    if (!holder.stream) {
      const stream = createStream();

      holder.stream = stream;
      void pump.attach(id, holder, stream);
    } else if (agent && rail.shouldAcknowledgeAlerts() && canAcknowledge(holder) && rail.selected() === agent.id) {
      connected.held.acknowledge(agent.id);
    }

    return size;
  };

  const hide = (id: string): void => {
    const holder = holders.get(id);

    holder?.stopClipboard?.();
    holder?.emulator.blur?.();

    if (holder) {
      holder.emulator.setRestoring?.(false);
      holder.host = null;

      if (exited(id)) discard(id, true);
      else {
        holder.emulator.park?.();
        void release(id, holder).then(watches.reconcile);
        scheduleRelease(id, holder);
      }
    }
  };

  const unsubscribe = rail.onRenumber(moves => {
    const carried: string[] = [];

    for (const [id, now] of moves) {
      if (watches.unseen(id)) {
        watches.markUnseen(id, false);

        if (now !== null) carried.push(now);
      }

      void watches.stop(id);
      watches.setBubbled(id, false);
      handles.set(id, VIEWED, false);
      failures.dismiss(id);
      discard(id, true);
    }

    for (const id of carried) watches.markUnseen(id, true);
  });

  if (emulatorOwner) onCleanup(unsubscribe);

  return {
    prepare: createPrepare({ createEmulator, copy: clipboard.program, adopt: (id, emulator) => void holderFor(id, emulator) }),
    emulatorFor,
    show,
    hide,
    redraw: () => { for (const holder of holders.values()) if (holder.host) holder.emulator.redraw?.(); },
    resize: (id, size, changedOnly) => { if (!refusedForNoId("terminal.resize", id)) resize(id, size, changedOnly); },
    setFontSize: (size) => { fontSize = size;

 for (const holder of holders.values()) holder.emulator.setFontSize(size); },
    isAtBottom: (id) => viewFor(views, id).atBottom(),
    rows: (id) => id === null ? null : viewFor(views, id).rows(),
    returnToBottom: (id) => { if (holders.has(id)) holderFor(id).returnToBottom(); else resetView(viewFor(views, id)); },
    copy: clipboard.copy,
    paste: clipboard.paste,
    pasteDropped: clipboard.pasteDropped,
    exited,
    unseen: watches.unseen,
    viewedInBubble: watches.bubbled,
    viewing: (id, on) => {
      watches.setBubbled(id, on);

      if (on) {
        handles.set(id, VIEWED, true);
        watches.markUnseen(id, false);
      } else {
        handles.set(id, VIEWED, false);
        holders.get(id)?.emulator.blur?.();
      }
    },
    failure: (id) => failures.shown(id)?.entry.message ?? null,
    retry: (id) => failures.shown(id)?.entry.retry ?? null,
    dismiss: failures.dismiss,
    dispose: () => {
      disposed = true;
      unsubscribe();

      watches.stopAll();

      for (const [id, holder] of holders) {
        void release(id, holder);
        holder.stopClipboard?.();
        holder.emulator.dispose();
      }

      holders.clear();
    },
  };
};
