import { onCleanup } from "solid-js";

/** Appearance focus belongs to its requesting action, never to a later reply or mount.
 * Focus choices invalidate it permanently, including a trip away and back to the same element.
 * `choose` invalidates older requests before an asynchronous destination has an element to focus.
 */
const revisions = new WeakMap<Document, { value: number; pending: Map<AbortController, ((target: EventTarget | null) => boolean) | undefined>; moving: boolean; native: HTMLElement | null }>();

export const captureFocus = (choose = false): ((move: () => void) => boolean) & { signal: (contains?: (target: EventTarget | null) => boolean) => AbortSignal; target: (destination: () => HTMLElement | null | undefined) => HTMLElement } => {
  let revision = revisions.get(document);

  if (!revision) {
    revision = { value: 0, pending: new Map(), moving: false, native: null };
    revisions.set(document, revision);
    const current = revision;

    const invalidate = (event: Event) => {
      if (event.type === "focusin" && (current.moving || current.native === event.target)) {
        current.native = null;

        return;
      }

      current.native = null;
      current.value++;

      for (const [pending, contains] of current.pending) {
        if (contains?.(event.target)) continue;
        current.pending.delete(pending);
        pending.abort();
      }
    };

    // listener-owner: the revision outlives whichever component first asked for focus, so no owner removes this.
    document.addEventListener("focusin", invalidate, true);
    // ui-sdk dismisses an outside press from a window capture listener, which runs before any document one: a close that queues focus captures its permission after the press has invalidated the older ones only if this listener sits there too.
    // listener-owner: as above, the revision outlives whichever component first asked for focus.
    window.addEventListener("pointerdown", invalidate, true);
  }

  if (choose) {
    revision.native = null;
    revision.value++;

    for (const pending of revision.pending.keys()) { revision.pending.delete(pending); pending.abort(); }
  }

  const captured = revision.value;
  let used = false;
  let cancellation: AbortController | undefined;

  const focus = (move: () => void): boolean => {
    if (used) return false;
    used = true;

    if (cancellation) revision.pending.delete(cancellation);

    if (revision.value !== captured) return false;
    const previous = revision.moving;
    revision.moving = true;

    try { move(); } finally { revision.moving = previous; }

    return true;
  };

  // Library focus callbacks cannot all be cancelled directly. Their owner can dismiss the stale
  // appearance through its normal library control before that callback finds a connected input.
  return Object.assign(focus, {
    target: (destination: () => HTMLElement | null | undefined) => {
      let target = document.activeElement instanceof HTMLElement ? document.activeElement : document.body;
      focus(() => {
        target = destination() ?? target;

        if (target !== document.activeElement) {
          revision.native = target;
          queueMicrotask(() => { if (revision.native === target) revision.native = null; });
        }
      });

      return target;
    },
    signal: (contains?: (target: EventTarget | null) => boolean) => {
      if (!cancellation) {
        cancellation = new AbortController();

        if (!used) {
          if (revision.value !== captured) cancellation.abort();
          else revision.pending.set(cancellation, contains);
        }
      }

      return cancellation.signal;
    },
  });
};

export type FocusTarget = `bubble.${string}` | "terminal.new" | "pane.terminal" | "thread.composer" | "ask.input" | "shelf.tabs" | "shelf.first" | "rail.selected" | `changes.icon.${string}` | "pad.changes" | `project.tab.${string}`;

type Provided = HTMLElement | (() => HTMLElement | null | undefined);

const providers = new Map<FocusTarget, () => HTMLElement | null | undefined>();

export const provideFocusTarget = (name: FocusTarget, element: Provided): void => {
  const resolve = element instanceof HTMLElement ? () => element : element;

  providers.set(name, resolve);
  onCleanup(() => { if (providers.get(name) === resolve) providers.delete(name); });
};

export const focusTarget = (name: FocusTarget): HTMLElement | undefined => {
  const element = providers.get(name)?.();

  return element?.isConnected ? element : undefined;
};

export const inCentre = (element: Element): boolean => element.closest(".pane-screen") !== null;

export const focusCentre = (): { waiting: boolean } | undefined => {
  const screen = focusTarget("pane.terminal");
  const host = screen?.closest<HTMLElement>(".pane-screen");

  if (!screen || !host || !("live" in host.dataset) || host.closest("[inert], [hidden]")) return undefined;

  screen.focus({ preventScroll: true });

  return { waiting: "waiting" in host.dataset };
};

const TEXT_ENTRY = "input,textarea,[contenteditable]:not([contenteditable=false]),.xterm,[role=textbox]";

export const isTextEntry = (element: Element | null | undefined): boolean => element?.closest(TEXT_ENTRY) != null;

const OPEN_LAYER = '.drawer[data-open="true"], [role=dialog], [role=alertdialog], [role=menu]';

export const layerOpen = (withDrag = false): boolean => document.querySelector(withDrag ? `${OPEN_LAYER}, [data-dnd-dragging]` : OPEN_LAYER) !== null;

export const layerHoldsKeys = (): boolean => document.querySelector('.drawer[data-open="true"], [role=dialog], [role=alertdialog], [role=menu][data-open]') !== null;

export const queueFocus = (move: () => void): void => {
  const focus = captureFocus();

  queueMicrotask(() => focus(move));
};

export const returnFocus = (element: Element | null): void => queueFocus(() => { if (element instanceof HTMLElement && element.isConnected) element.focus({ preventScroll: true }); });

export const historyRegion = (focus: Element | null): string => {
  const region = focus?.closest<HTMLElement>("[data-history-region]")
    ?? focus?.closest(".drawer")?.querySelector<HTMLElement>("[data-history-region]");

  return region?.dataset.historyRegion ?? "";
};

/** Call right after closing the Drawer, which can happen before the deletion event drops the row. */
export const keepRegionFocus = async (refresh: () => Promise<void>, row: string) => {
  const region = document.activeElement?.closest<HTMLElement>("[data-history-region]");
  const survivor = captureFocus();
  await refresh();

  survivor(() => {
    if ((document.activeElement && document.activeElement !== document.body) || !region?.isConnected) return;
    const first = region.querySelector<HTMLElement>(row);

    if (!first && !region.hasAttribute("tabindex")) region.tabIndex = -1;
    (first ?? region).focus({ preventScroll: true });
  });
};
