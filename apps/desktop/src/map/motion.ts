import { animate, animateLayout } from "motion";
import { durationMs, easingOutCurve } from "../ui/reorderMotion";

export type Rect = { x: number; y: number; width: number; height: number };

export type Handle = { complete: () => void; finished: Promise<unknown> };

export type Size = { width: number; height: number };

const none = "translate(0px, 0px) scale(1)";

/** The stage squeezed, by one factor on both axes, to cover `rect`: where a level starts when it grows out of its tile. */
const into = (rect: Rect, stage: Size) => {
  const scale = Math.max(rect.width / stage.width, rect.height / stage.height);

  return `translate(${rect.x + (rect.width - stage.width * scale) / 2}px, ${rect.y + (rect.height - stage.height * scale) / 2}px) scale(${scale})`;
};

/** The stage enlarged, by one factor on both axes, until `rect` covers it: where a level ends when it grows past the edges. */
const past = (rect: Rect, stage: Size) => {
  const scale = Math.max(stage.width / rect.width, stage.height / rect.height);

  return `translate(${(stage.width - rect.width * scale) / 2 - rect.x * scale}px, ${(stage.height - rect.height * scale) / 2 - rect.y * scale}px) scale(${scale})`;
};

export const zoomHandles = (from: HTMLElement, to: HTMLElement, rect: Rect, direction: "in" | "out", stageSize: Size, ease: ReturnType<typeof easingOutCurve>, reduced: boolean): Handle[] => {
  if (reduced) return fadeHandles(from, to, true);

  const duration = durationMs("--duration-layout") / 1000;
  const [leave, enter] = direction === "in" ? [past(rect, stageSize), into(rect, stageSize)] : [into(rect, stageSize), past(rect, stageSize)];

  return [animate(from, { transform: [none, leave], opacity: [1, 0] }, { duration, ease }), animate(to, { transform: [enter, none], opacity: [0, 1] }, { duration, ease })];
};

export const fadeHandles = (from: HTMLElement, to: HTMLElement, reduced: boolean): Handle[] => {
  const duration = durationMs(reduced ? "--duration-reduced" : "--duration-crossfade") / 1000;

  return [animate(from, { opacity: [1, 0] }, { duration }), animate(to, { opacity: [0, 1] }, { duration })];
};

/** Re-sizes every tile of a level at once: tiles move, grounds resize, so text is never scaled (PM3a). */
export const resizeLevel = (layer: HTMLElement, reduced: boolean, apply: () => void) => {
  if (reduced) {
    apply();
    animate(layer, { opacity: [0, 1] }, { duration: durationMs("--duration-reduced") / 1000 });

    return Promise.resolve();
  }

  for (const tile of layer.querySelectorAll(".map-tile")) tile.setAttribute("data-layout", "position");

  for (const ground of layer.querySelectorAll(".map-tile-ground")) ground.setAttribute("data-layout", "both");

  return Promise.resolve(animateLayout(layer, async () => apply(), { duration: durationMs("--duration-layout") / 1000, ease: easingOutCurve() })).finally(() => {
    for (const tagged of layer.querySelectorAll("[data-layout]")) tagged.removeAttribute("data-layout");
  });
};
