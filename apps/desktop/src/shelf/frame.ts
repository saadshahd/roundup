import type { ActivationSource } from "../keys/registry";
import { createEffect, createMemo, createSignal, flush, untrack, type Accessor } from "solid-js";
import { copy } from "./copy";
import { saveViewer, viewer } from "../resize/viewer";
import { createSlideLifetime } from "../ui/slideLifetime";

export const PAD_ICON = "sticky-note";

export const SHELF_TABS = [
  { value: "todos", label: copy.todos, icon: "check" },
  { value: "pads", label: copy.pads, icon: PAD_ICON },
] as const;

export type ShelfTab = (typeof SHELF_TABS)[number]["value"];

type ShelfPhase = "closed" | "peeking" | "open";

type Kept = { open: boolean; tab: ShelfTab; maximised: boolean };

/** A call reads what every call before it in the same turn wrote. */
const createSettled = <Args extends unknown[]>(run: (...args: Args) => void) => (...args: Args): void => {
  flush();
  run(...args);
};

export type ShelfFrame = {
  open: Accessor<boolean>;
  peeking: Accessor<boolean>;
  covering: Accessor<boolean>;
  peek: () => void;
  unpeek: () => void;
  promote: () => void;
  rendered: Accessor<boolean>;
  /** Whether it sits at its open position; one frame behind `open` while it slides in. */
  shown: Accessor<boolean>;
  animated: Accessor<boolean>;
  keyed: Accessor<boolean>;
  maximised: Accessor<boolean>;
  toggleMaximise: (source?: ActivationSource) => void;
  unmaximise: () => void;
  tab: Accessor<ShelfTab>;
  setTab: (tab: ShelfTab) => void;
  toggle: (source?: ActivationSource) => void;
  fold: (source?: ActivationSource, slides?: boolean) => void;
  unfold: (source?: ActivationSource) => void;
  folding: Accessor<boolean>;
  attach: (element: HTMLElement) => void;
  sliding: Accessor<boolean>;
  settle: () => void;
  overlaid: Accessor<boolean>;
  setOverlaid: (overlaid: boolean) => void;
};

/** One open state and open tab for every Project, so a Project switch changes none of them. */
export const createShelfFrame = (path: Accessor<string | null>, reducedMotion: Accessor<boolean>, reflow: (() => void) | undefined, initialOpen = true, surface: Accessor<string> = () => "shelf", maximisedByDefault: (surface: string) => boolean = () => false): ShelfFrame => {
  const restored = createMemo(() => {
    const at = path();
    const side = surface();
    const kept = at === null ? null : untrack(viewer);
    const stored = kept === null ? null : side === "shelf" ? kept.frame : kept.surfaces[side] === undefined ? null : { maximised: kept.surfaces[side], open: undefined, tab: undefined };
    const opened = stored === null || stored === undefined ? initialOpen : stored.open ?? true;
    const phase: ShelfPhase = opened ? "open" : "closed";

    return { maximised: stored?.maximised ?? untrack(() => maximisedByDefault(side)), animated: false, phase, covered: false, shown: opened, tab: stored?.tab ?? "todos" };
  });

  const [maximised, setMaximised] = createSignal(() => restored().maximised);
  const [overlaid, setOverlaid] = createSignal(false);
  const [phase, setPhase] = createSignal<ShelfPhase>(() => restored().phase);
  // A peek keeps covering the centre while it slides back, so the layout does not reserve width for a Shelf that never opened.
  const [covered, setCovered] = createSignal(() => restored().covered);
  const open = () => phase() === "open";
  const peeking = () => phase() === "peeking";
  const [element, setElement] = createSignal<HTMLElement>();
  const lifetime = createSlideLifetime(() => [element()]);
  const [shown, setShown] = createSignal(() => restored().shown);
  const [animated, setAnimated] = createSignal(() => restored().animated);
  const [keyed, setKeyed] = createSignal(false);
  const [folding, setFolding] = createSignal(false);
  const [tab, setTabSignal] = createSignal(() => restored().tab);

  // Reads lag writes within one turn, so a caller that has just written passes what it wrote.
  const save = (changed: Partial<Kept> = {}) => untrack(() => {
    if (path() === null) return;
    const kept: Kept = { open: open(), tab: tab(), maximised: maximised(), ...changed };

    if (surface() === "shelf") saveViewer({ frame: kept });
    else saveViewer({ surfaces: { ...viewer().surfaces, [surface()]: kept.maximised } });
  });

  createEffect(restored, () => lifetime.settle(), { defer: true });

  createEffect(reducedMotion, (reduced) => {
    if (!reduced) return;

    setAnimated(false);
    lifetime.settle();
  }, { defer: true });

  // A finished slide leaves no `animated` behind, so a later Project switch changes no attribute from true.
  createEffect(lifetime.sliding, (sliding) => { if (!sliding) setAnimated(false); }, { defer: true });

  const rendered = () => phase() !== "closed" || lifetime.exiting();

  let restoreAfterExit = false;

  createEffect(lifetime.exiting, (exiting) => {
    if (exiting || !restoreAfterExit) return;

    restoreAfterExit = false;
    setMaximised(false);
    save({ maximised: false });
  }, { defer: true });

  const move = (to: ShelfPhase, slides: boolean, remember: boolean, source: ActivationSource = "pointer", fold = false) => {
    // One update: `rendered` must never read false between the phase and the exit retention changing.
    setAnimated(slides);
    setKeyed(source === "key");
    setFolding(fold);
    setCovered(to === "peeking" || (to === "closed" && covered()));
    setPhase(to);
    lifetime.retarget(to !== "closed", slides);

    if (remember) save({ open: to === "open" });

    if (to === "closed") {
      setShown(false);

      return;
    }

    if (slides) {
      flush();
      reflow?.();
    }

    setShown(true);
  };

  const toggle = (source: ActivationSource = "pointer") => {
    if (peeking()) {
      promote();

      return;
    }

    move(open() ? "closed" : "open", !reducedMotion(), true, source);
  };

  const unfold = (source: ActivationSource = "pointer") => {
    if (peeking()) promote();
    else if (phase() === "closed") move("open", !reducedMotion() && source !== "key", true, source, true);
  };

  const promote = () => {
    if (!peeking()) return;

    lifetime.settle();
    setAnimated(false);
    setCovered(false);
    setPhase("open");
    save({ open: true });
  };

  const peek = () => {
    if (path() === null || phase() !== "closed") return;

    move("peeking", !reducedMotion(), false);
  };

  const unpeek = () => {
    if (!peeking()) return;

    move("closed", !reducedMotion(), false);
  };

  const toggleMaximise = (source: ActivationSource = "pointer") => {
    const next = !maximised();

    setAnimated(!reducedMotion());
    setKeyed(source === "key");
    setMaximised(next);
    save({ maximised: next });
  };

  const unmaximise = () => {
    if (!maximised()) return;

    // A closing slide carries the full-width Shelf out whole; the width drops once it has left.
    if (lifetime.exiting()) {
      restoreAfterExit = true;

      return;
    }

    setMaximised(false);
    save({ maximised: false });
  };

  const setTab = (next: ShelfTab) => {
    setTabSignal(next);
    save({ tab: next });
  };

  return {
    open,
    peeking,
    covering: () => covered() && rendered(),
    peek: createSettled(peek),
    unpeek: createSettled(unpeek),
    promote: createSettled(promote),
    maximised,
    toggleMaximise: createSettled(toggleMaximise),
    unmaximise: createSettled(unmaximise),
    rendered,
    shown,
    animated,
    keyed,
    tab,
    setTab: createSettled(setTab),
    toggle: createSettled(toggle),
    fold: createSettled((source: ActivationSource = "pointer", slides = true) => { if (open()) move("closed", slides && !reducedMotion(), false, source, true); }),
    unfold: createSettled(unfold),
    folding,
    attach: setElement,
    sliding: lifetime.sliding,
    settle: lifetime.settle,
    overlaid,
    setOverlaid,
  };
};
