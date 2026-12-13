import { durationMs, easingOut } from "./reorderMotion";
import { createEffect, createSignal, onCleanup, untrack, type Accessor } from "solid-js";

export type SlideLifetime = {
  sliding: Accessor<boolean>;
  exiting: Accessor<boolean>;
  retarget: (open: boolean, animated: boolean) => void;
  settle: () => void;
  animatable: () => boolean;
};

export const createSlideLifetime = (elements: Accessor<readonly (HTMLElement | undefined)[]>): SlideLifetime => {
  const [sliding, setSliding] = createSignal(false, { ownedWrite: true });
  const [exiting, setExiting] = createSignal(false, { ownedWrite: true });
  let revision = 0;
  let frame: number | undefined;

  const settle = () => {
    revision++;
    cancelAnimationFrame(frame ?? 0);
    setSliding(false);
    setExiting(false);
  };

  onCleanup(settle);

  return {
    sliding,
    exiting,
    settle,
    animatable: () => "getAnimations" in Element.prototype && elements().some(element => element !== undefined),
    retarget: (open, animated) => {
      const current = ++revision;

      cancelAnimationFrame(frame ?? 0);

      setSliding(animated);
      setExiting(animated && !open);

      if (!animated) return;

      frame = requestAnimationFrame(() => {
        if (current !== revision) return;
        const hosts = elements().filter(element => element !== undefined);

        if (hosts.length === 0) return;
        const animations = hosts.flatMap(element => element.getAnimations?.() ?? []);
        const complete = () => { if (current === revision) settle(); };

        if (animations.length === 0) complete();
        else void Promise.allSettled(animations.map(animation => animation.finished)).then(complete);
      });
    },
  };
};

const hiddenLeft = (host: HTMLElement) => parseFloat(getComputedStyle(host).clipPath.match(/inset\(\S+ \S+ \S+ ([\d.]+)px\)/)?.[1] ?? "0");

export const createMaximiseSlide = (element: Accessor<HTMLElement | undefined>, active: Accessor<boolean>) => {
  let slide: Animation | undefined;

  const cancel = () => {
    const host = untrack(element);

    slide?.cancel();
    slide = undefined;

    if (host) host.style.minWidth = "";
  };

  createEffect(() => [active(), element()] as const, ([isActive]) => { if (!isActive) cancel(); });
  onCleanup(cancel);

  return {
    cancel,
    visibleWidth: () => {
      const host = element();

      return host ? host.getBoundingClientRect().width - (slide ? hiddenLeft(host) : 0) : 0;
    },
    start: (before: number, key: boolean, settled: () => void = () => {}) => {
      cancel();
      const host = element();

      if (!active() || !host?.animate) return;
      const after = host.getBoundingClientRect().width;
      const hidden = Math.abs(after - before);

      if (hidden < 1) return;
      const grows = after > before;

      if (!grows) host.style.minWidth = `${before}px`;

      const inset = (px: number) => "inset(0 0 0 " + px + "px)";

      const current = host.animate([
        { clipPath: inset(grows ? hidden : 0) },
        { clipPath: inset(grows ? 0 : hidden) },
      ], { duration: durationMs(key ? "--duration-key" : "--duration-drawer", host), easing: easingOut(host) });

      slide = current;

      const complete = () => {
        if (slide !== current) return;

        slide = undefined;
        host.style.minWidth = "";
        settled();
      };

      void current.finished.then(complete, complete);
    },
  };
};
