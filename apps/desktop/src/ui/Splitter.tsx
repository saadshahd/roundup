import { copy } from "./copy";
import { resizable } from "@ui-sdk/core/resizable";
import { usePart, usePrimitive } from "@ui-sdk/solid/primitive";
import { makeEventListener } from "@solid-primitives/event-listener";
import { createWritableMemo } from "@solid-primitives/memo";
import { createSignal, createUniqueId, flush, onSettled } from "solid-js";
import type { Side } from "../resize/widths";
import { withOptions } from "./primitiveOptions";
import "./Splitter.css";

const group = withOptions(resizable);

const unreleased = (details: { reason: string; event?: unknown }) =>
  details.reason === "drag" && !details.event;

const edgeJump = (side: Side, key: string, maximum: number): number | undefined => {
  switch (key) {
    case "Enter": return side.fallback;
    case "Home": return side.collapsedAt ?? side.min;
    case "End": return maximum;
    default: return undefined;
  }
};

const STEP = 16;

const LARGE_STEP = 64;

const stopAtMinimum = (side: Side, event: KeyboardEvent, now: number): number | undefined => {
  const shrinking = side.direction === 1 ? "ArrowLeft" : "ArrowRight";

  if (side.collapsedAt === undefined || event.key !== shrinking || now <= side.collapsedAt) return undefined;

  return Math.max(side.min, now - (event.shiftKey ? LARGE_STEP : STEP));
};

const boundsOf = (side: Side, maximum: number, percent: (px: number) => number) => {
  const minSize = percent(side.min);
  const maxSize = percent(maximum);
  const { collapsedAt } = side;

  return collapsedAt === undefined ? { minSize, maxSize } : { minSize, maxSize, collapsible: true, collapsedSize: percent(collapsedAt) };
};

const observeLayout = (root: HTMLElement, opposite: () => "shelf" | "rail", onMeasure: (width: number, opposite: number) => void) => {
  const measure = () => {
    const panel = root.querySelector<HTMLElement>(`[data-layout-panel="${opposite()}"]`);

    onMeasure(root.getBoundingClientRect().width || 1, panel && !panel.hidden ? panel.getBoundingClientRect().width : 0);
  };

  measure();
  const observer = new ResizeObserver(measure);

  observer.observe(root);

  for (const panel of root.querySelectorAll<HTMLElement>("[data-layout-panel]")) observer.observe(panel);

  return () => observer.disconnect();
};

const listenToPress = (end: () => void, cancel: () => void) => {
  const removers = [
    makeEventListener(window, "pointerup", end, true),
    makeEventListener(window, "pointercancel", cancel, true),
    makeEventListener(window, "blur", cancel),
    makeEventListener(window, "keydown", (key) => {
      if (key.key !== "Escape") return;

      key.preventDefault();
      key.stopPropagation();
      cancel();
    }, true),
  ];

  return () => {
    for (const remove of removers) remove();
  };
};

export function Splitter(props: {
  side: Side;
  class?: string;
  disabled?: boolean;
  hidden?: boolean;
  onDragging?: (dragging: boolean) => void;
}) {
  let edge!: HTMLDivElement;
  let endHold: (() => void) | undefined;
  const id = createUniqueId();
  const [extent, setExtent] = createSignal(1);
  const [other, setOther] = createSignal(0);
  const [pixels, setPixels] = createWritableMemo(() => props.side.now());
  const [aborting, setAborting] = createSignal(false);
  const first = () => props.side.direction === 1;

  const maximum = () =>
    Math.max(props.side.min, Math.min(props.side.room(), extent() - other()));

  const percent = (px: number) => (px / extent()) * 100;

  const pixelsOf = (layout: number[]) =>
    Math.round((layout[first() ? 0 : 1]! * extent()) / 100);

  const layout = () => {
    const side = percent(pixels());

    return first() ? [side, 100 - side] : [100 - side, side];
  };

  const primitive = usePrimitive(group, () => ({
    layout: layout(),
    step: percent(STEP),
    largeStep: percent(LARGE_STEP),
    disabled: props.disabled === true || props.hidden === true || aborting(),
    onLayoutChange: (next, details) => {
      if (details.reason === "resize") {
        details.cancel();

        return;
      }

      if (unreleased(details)) return;
      const px = pixelsOf(next);

      setPixels(px);
      props.side.preview(px);
    },
    onLayoutCommit: (next, details) => {
      if (!unreleased(details)) props.side.commit(pixelsOf(next));
    },
  }));

  const bounds = () => boundsOf(props.side, maximum(), percent);

  const resize = (px: number) => {
    if (props.disabled || props.hidden || endHold) return;

    primitive.api.resize(`${id}-side`, percent(px));
  };

  const keyDown = (event: KeyboardEvent) => {
    const jump = edgeJump(props.side, event.key, maximum()) ?? stopAtMinimum(props.side, event, pixels());

    if (jump === undefined || event.altKey || event.ctrlKey || event.metaKey) return;

    event.preventDefault();
    resize(jump);
  };

  const reset = (event: MouseEvent) => {
    event.preventDefault();
    resize(props.side.fallback);
  };

  const abandon = (origin: number, pointerId: number) => {
    setPixels(origin);
    props.side.preview(origin);
    flush();
    setAborting(true);
    flush();
    setAborting(false);

    if (edge.hasPointerCapture?.(pointerId))
      edge.releasePointerCapture(pointerId);
  };

  const press = (event: PointerEvent) => {
    if (event.button !== 0 || props.disabled || props.hidden) return;

    edge.focus({ preventScroll: true });
    endHold?.();

    const origin = pixels();

    const end = () => {
      stopListening();
      endHold = undefined;
      props.onDragging?.(false);
    };

    const cancel = () => {
      abandon(origin, event.pointerId);
      end();
    };

    endHold = end;
    props.onDragging?.(true);
    const stopListening = listenToPress(end, cancel);
  };

  onSettled(() => {
    const root = edge.closest<HTMLElement>("[data-layout-root]");

    if (!root) throw new Error(copy.resizeUnavailable);

    const stopObserving = observeLayout(
      root,
      () => (first() ? "shelf" : "rail"),
      (width, opposite) => {
        setExtent(width);
        setOther(opposite);
      },
    );

    // listener-owner: onSettled refuses onCleanup, so the cleanup it returns removes this.
    edge.addEventListener("pointerdown", press, true);

    return () => {
      endHold?.();
      stopObserving();
      edge.removeEventListener("pointerdown", press, true);
    };
  });

  const panel = (name: "side" | "rest") =>
    usePart(
      primitive,
      "panel",
      () => name === "side" ? { id: `${id}-${name}`, ...bounds() } : { id: `${id}-${name}` },
      {
        class: "app-splitter-shim",
        style: () => ({ "inline-size": `${extent() / 2}px` }),
      },
      "div",
    );

  const edgeElement = usePart(
    primitive,
    "handle",
    () => ({ id: `${id}-edge` }),
    {
      ref: (element: HTMLDivElement) => {
        edge = element;
      },
      get class() {
        return ["resize-edge", "app-splitter", props.class];
      },
      get hidden() {
        return props.hidden;
      },
      get "aria-label"() {
        return props.side.label;
      },
      get "aria-valuetext"() {
        return copy.pixelWidth(pixels());
      },
      onKeyDown: keyDown,
      onDblClick: reset,
    },
    "div",
  );

  const order = () => first() ? ["side", "rest"] as const : ["rest", "side"] as const;

  return (
    <>
      {panel(order()[0])}
      {edgeElement}
      {panel(order()[1])}
    </>
  );
}
