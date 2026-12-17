import { createSignal } from "solid-js";
import { animate } from "motion";
import { durationMs, easingOutCurve } from "./reorderMotion";

export const PULL_FAST = 0.5;

export const PULL_WINDOW = 100;

export const PULL_RESIST = 0.3;

export const PULL_SLOP = 4;

type Sample = { x: number; at: number };

export const resisted = (raw: number, extent: number) => raw < 0 ? raw * PULL_RESIST : raw > extent ? extent + (raw - extent) * PULL_RESIST : raw;

export const speedOver = (samples: readonly Sample[], now: number) => {
  const recent = samples.filter(sample => now - sample.at <= PULL_WINDOW);
  const first = recent[0];
  const last = recent.at(-1);

  return first && last && last.at > first.at ? (last.x - first.x) / (last.at - first.at) : 0;
};

export const shutsOn = (position: number, extent: number, speed: number) => Math.abs(speed) > PULL_FAST ? speed > 0 : position > extent / 2;

export type PullOptions = {
  extent: () => number;
  shut: () => boolean;
  reduced: () => boolean;
  now: () => number;
  begin: () => void;
  settle: (shut: boolean) => void;
};

export const createPull = (options: PullOptions) => {
  const [position, setPosition] = createSignal<number | null>(null);
  let motion: { stop: () => void } | undefined;
  let grab: { x: number; from: number; extent: number; moved: boolean; samples: Sample[] } | undefined;
  let dragged = false;

  const stop = () => { motion?.stop(); motion = undefined; };

  const reset = () => { stop(); grab = undefined; setPosition(null); };

  const go = (shut: boolean, extent: number, key = false) => {
    const to = shut ? extent : 0;
    const from = position() ?? (options.shut() ? extent : 0);

    stop();

    const done = () => { motion = undefined; options.settle(shut); setPosition(null); };

    if (options.reduced() || from === to) {
      done();

      return;
    }

    motion = animate(from, to, { duration: durationMs(key ? "--duration-key" : "--duration-drawer") / 1000, ease: easingOutCurve(), onUpdate: setPosition, onComplete: done });
  };

  return {
    position,
    reset,
    down: (event: PointerEvent) => {
      if (event.button !== 0) return;
      dragged = false;

      const extent = options.extent();
      const live = motion !== undefined;

      stop();

      grab = { x: event.clientX, from: position() ?? (options.shut() ? extent : 0), extent, moved: live, samples: [{ x: event.clientX, at: options.now() }] };

      if (live) dragged = true;

      if (event.currentTarget instanceof Element) event.currentTarget.setPointerCapture?.(event.pointerId);
    },
    move: (event: PointerEvent) => {
      if (!grab) return;

      const dx = event.clientX - grab.x;

      if (!grab.moved) {
        if (Math.abs(dx) < PULL_SLOP) return;
        grab.moved = true;
        dragged = true;

        if (options.shut()) { setPosition(grab.from); options.begin(); }
      }

      grab.samples.push({ x: event.clientX, at: options.now() });
      setPosition(resisted(grab.from + dx, grab.extent));
    },
    up: () => {
      const lifted = grab;

      grab = undefined;

      if (!lifted?.moved) return;

      go(shutsOn(position() ?? lifted.from, lifted.extent, speedOver(lifted.samples, options.now())), lifted.extent);
    },
    press: (extent: number, key = false) => {
      if (dragged) {
        dragged = false;

        return;
      }

      if (options.shut()) {
        setPosition(extent);
        options.begin();
        go(false, extent, key);

        return;
      }

      go(true, extent, key);
    },
  };
};
