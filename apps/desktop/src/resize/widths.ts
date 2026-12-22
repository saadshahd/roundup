import { copy } from "./copy";
import { createSignal, untrack, type Accessor } from "solid-js";
import { saveViewer, viewer, type Viewer } from "./viewer";

type Limits = { min: number; max: number; fallback: number };

const RAIL: Limits = { min: 312, max: 480, fallback: 348 };

export const STRIP_WIDTH = 56;

const SHELF: Limits = { min: 240, max: 560, fallback: 320 };

const limited = (px: number, limits: Limits): number => Math.min(limits.max, Math.max(limits.min, px));

export const railEffective = (stored: number): number => limited(stored, RAIL);

export const shelfEffective = (stored: number): number => limited(stored, SHELF);

export type Side = {
  label: string;
  direction: 1 | -1;
  min: number;
  fallback: number;
  now: Accessor<number>;
  room: Accessor<number>;
  preview: (px: number) => void;
  commit: (px: number) => void;
  collapsedAt?: number;
};

export type Widths = {
  rail: Side;
  collapsed: Accessor<boolean>;
  laidOut: Accessor<boolean>;
  setCollapsed: (collapsed: boolean, slide?: boolean, remember?: boolean) => void;
  settleLayout: () => void;
  shelf: Side;
  style: () => Record<string, string>;
  attach: (element: HTMLElement) => void;
};

export const createWidths = (path: Accessor<string | null>): Widths => {
  const stored = (): Viewer | null => path() === null ? null : untrack(viewer);

  const [rail, setRail] = createSignal(() => stored()?.rail ?? RAIL.fallback);

  const [shelf, setShelf] = createSignal(() => stored()?.shelf ?? SHELF.fallback);

  const [collapsed, setCollapsedSignal] = createSignal(() => stored()?.collapsed ?? false);

  const [laidOut, setLaidOut] = createSignal(() => stored()?.collapsed ?? false);

  const setBoth = (next: boolean) => { setCollapsedSignal(next); setLaidOut(next); };

  let element: HTMLElement | undefined;

  const railNow = () => laidOut() ? STRIP_WIDTH : railEffective(rail());

  const shelfNow = () => shelfEffective(shelf());

  const save = (patch: Partial<Viewer> = {}) => {
    if (path() !== null) saveViewer({ rail: rail(), shelf: shelf(), collapsed: collapsed(), ...patch });
  };

  const write = (railPx: number, shelfPx: number) => {
    element?.style.setProperty("--rail-width", `${railPx}px`);
    element?.style.setProperty("--shelf-span", `${shelfPx}px`);
  };

  return {
    collapsed,
    laidOut,
    setCollapsed: (next, slide = false, remember = true) => {
      if (slide) setCollapsedSignal(next);
      else setBoth(next);

      if (remember) save({ collapsed: next });
    },
    settleLayout: () => setLaidOut(untrack(collapsed)),
    rail: {
      label: copy.resizeRail,
      direction: 1,
      min: RAIL.min,
      fallback: RAIL.fallback,
      now: railNow,
      room: () => RAIL.max,
      collapsedAt: STRIP_WIDTH,
      preview: (px) => write(px <= STRIP_WIDTH ? STRIP_WIDTH : railEffective(px), shelfEffective(shelf())),
      commit: (px) => {
        if (px <= STRIP_WIDTH) {
          setBoth(true);
          save({ collapsed: true });
        } else {
          const width = limited(px, RAIL);

          setBoth(false);
          setRail(width);
          save({ collapsed: false, rail: width });
        }
      },
    },
    shelf: {
      label: copy.resizeShelf,
      direction: -1,
      min: SHELF.min,
      fallback: SHELF.fallback,
      now: shelfNow,
      room: () => SHELF.max,
      preview: (px) => write(railNow(), shelfEffective(px)),
      commit: (px) => {
        const width = limited(px, SHELF);

        setShelf(width);
        save({ shelf: width });
      },
    },
    style: () => ({ "--rail-width": `${railNow()}px`, "--rail-peek-width": `${railEffective(rail())}px`, "--shelf-span": `${shelfNow()}px` }),
    attach: (el) => {
      element = el;
    },
  };
};
