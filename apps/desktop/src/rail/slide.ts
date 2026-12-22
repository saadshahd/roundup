import { createEffect, createSignal, untrack, type Accessor } from "solid-js";
import { createSlideLifetime } from "../ui/slideLifetime";
import type { Widths } from "../resize/widths";
import type { ActivationSource } from "../keys/registry";
import type { ShelfFrame } from "../shelf/frame";
import { railAtStart, railSliding, setRailAtStart, setRailSliding } from "./sliding";

export const railView = (widths: Widths | undefined, peeking: boolean | undefined) => {
  const collapsed = widths?.collapsed() === true;
  const laidOut = widths?.laidOut() === true || railSliding() || railAtStart();

  return { strip: collapsed || laidOut, peek: peeking === true || (laidOut && !collapsed) };
};

const slideOf = (animated: boolean, keyFold: boolean, reduced: boolean, atStart: boolean, source: "click" | "key") =>
  keyFold ? "none" as const : !animated ? undefined : reduced ? "fade" as const : atStart && source === "click" ? "fold" as const : source;

export const createRailSlide = (widths: Widths, reducedMotion: Accessor<boolean>) => {
  const lifetime = createSlideLifetime(() => [document.querySelector<HTMLElement>(".rail-body") ?? undefined]);
  const [motion, setMotion] = createSignal<"click" | "key" | "fold" | "fade" | "none">();

  createEffect(lifetime.sliding, sliding => { setRailSliding(sliding); });
  createEffect(lifetime.sliding, sliding => {
    if (sliding) return;
    setRailAtStart(false);
    widths.settleLayout();
    setMotion(undefined);
  });

  return {
    motion,
    animatable: lifetime.animatable,
    set: (collapsed: boolean, source: "click" | "key", remember = true, atStart = false) => {
      const keyFold = atStart && source === "key";
      const animated = lifetime.animatable() && !keyFold;
      const widensNow = atStart || collapsed && !reducedMotion();

      setMotion(slideOf(animated, keyFold, reducedMotion(), atStart, source));
      setRailAtStart(animated && atStart);
      widths.setCollapsed(collapsed, animated && !widensNow, remember);

      if (animated) queueMicrotask(() => lifetime.retarget(!collapsed, true));
      else lifetime.settle();
    },
    snap: (collapsed: boolean) => {
      widths.setCollapsed(collapsed, false, false);
      setMotion(undefined);
      lifetime.settle();
    },
  };
};

export const createCentreRide = (widths: Accessor<Widths | undefined>, slide: Accessor<string | undefined>, centre: Accessor<HTMLElement | undefined>) => {
  const sliding = () => slide() === "click" || slide() === "key";
  let strip = untrack(() => widths()?.laidOut() === true);

  createEffect(() => widths()?.laidOut() === true, now => {
    const element = centre();
    const lift = now && !strip && element !== undefined && untrack(sliding);

    strip = now;

    if (!lift) return;
    element.dataset.railLift = "";
    void getComputedStyle(element).transform;
    delete element.dataset.railLift;
  });

  return () => sliding() && widths()?.collapsed() === false && widths()?.laidOut() === true ? "" : undefined;
};

const motionOf = (source: ActivationSource) => source === "key" ? "key" : "click";

type Fold = { rail: boolean; bench: boolean };

export const createChangesFold = (changesOpen: Accessor<boolean>, widths: Pick<Widths, "collapsed">, railSlide: Pick<ReturnType<typeof createRailSlide>, "set" | "snap" | "animatable">, frame: Pick<ShelfFrame, "open" | "fold" | "unfold">, source: Accessor<ActivationSource>, project: Accessor<string | null>) => {
  const folds = new Map<string | null, Fold>();
  let at: string | null | undefined;
  let was = false;

  const reshow = (kept: Fold, rail: boolean) => {
    if (rail) kept.rail = false;
    else if (kept.rail) railSlide.snap(true);

    if (kept.bench) frame.fold("pointer", false);
  };

  const disown = (kept: Fold, rail: boolean, bench: boolean) => {
    if (!rail) kept.rail = false;

    if (bench) kept.bench = false;
  };

  const open_ = (at_: string | null, rail: boolean, bench: boolean) => {
    const how = source();

    if (!rail) railSlide.set(true, motionOf(how), false, true);
    frame.fold(how, how !== "key");

    // Recorded once both folds have landed, so the effect they re-run reads no half-made fold as a hand change.
    folds.set(at_, { rail: !rail, bench });
  };

  const restore = (kept: Fold, rail: boolean, bench: boolean) => {
    if (kept.rail && rail) railSlide.set(false, motionOf(source()), true, true);

    if (kept.bench && !bench) frame.unfold(source());
  };

  createEffect(() => [project(), changesOpen(), widths.collapsed(), frame.open()] as const, ([at_, open, rail, bench]) => {
    const switched = at_ !== at;
    const edge = open !== was;
    const kept = folds.get(at_);

    at = at_;
    was = open;

    if (switched) {
      if (open && kept) reshow(kept, rail);

      return;
    }

    if (!edge) {
      if (kept) disown(kept, rail, bench);

      return;
    }

    if (open) return open_(at_, rail, bench);

    folds.delete(at_);

    if (kept) restore(kept, rail, bench);
  });
};
