import { makeEventListener } from "@solid-primitives/event-listener";
import { debounce } from "@solid-primitives/scheduled";
import { onCleanup } from "solid-js";
import { layerOpen } from "../keys/focus";

export const PEEK_EDGE = 3;

export const PEEK_DWELL = 250;

export const PEEK_GRACE = 350;

export type EdgePeek = {
  edge: "leading" | "trailing";
  region: () => Element | null;
  sensor?: () => Element | null;
  handle?: string;
  state: { peeking: () => boolean; peek: () => void; unpeek: () => void };
  promote?: (target: Element) => void;
};

export const createEdgePeek = (peek: EdgePeek) => {
  let grace: number | undefined;
  const dwell = debounce(peek.state.peek, PEEK_DWELL);
  const hold = () => { window.clearTimeout(grace); grace = undefined; };

  const release = () => { grace ??= window.setTimeout(() => { grace = undefined; peek.state.unpeek(); }, PEEK_GRACE); };

  const onHandle = (target: EventTarget | null) => peek.handle !== undefined && target instanceof Element && target.closest(peek.handle) !== null;

  const inside = (target: EventTarget | null) => target instanceof Element && (peek.region()?.contains(target) === true || onHandle(target));

  const onSensor = (event: PointerEvent) => {
    const box = peek.sensor?.()?.getBoundingClientRect();

    return box !== undefined && event.clientX >= box.left && event.clientX < box.right && event.clientY >= box.top && event.clientY < box.bottom;
  };

  const atEdge = (event: PointerEvent) => event.pointerType === "mouse" && event.buttons === 0
    && ((peek.edge === "leading" ? event.clientX < PEEK_EDGE : event.clientX >= document.documentElement.clientWidth - PEEK_EDGE) || onSensor(event))
    && !onHandle(event.target)
    && !layerOpen(true);

  const use = (event: Event) => {
    if (peek.state.peeking() && event.target instanceof Element && inside(event.target)) peek.promote?.(event.target);
  };

  makeEventListener(document, "pointermove", (event) => {
    if (peek.state.peeking()) {
      if (event.buttons !== 0) use(event);

      if (inside(event.target)) hold();
      else release();

      return;
    }

    if (atEdge(event)) dwell();
    else dwell.clear();
  });

  makeEventListener(document.documentElement, "pointerleave", () => {
    dwell.clear();

    if (peek.state.peeking()) release();
  });

  makeEventListener(document, "pointerdown", (event) => {
    if (!peek.state.peeking()) return;

    if (inside(event.target)) use(event);
    else peek.state.unpeek();
  }, { capture: true });

  makeEventListener(document, "keydown", use, { capture: true });
  makeEventListener(document, "focusin", use);
  makeEventListener(document, "dragenter", use);

  onCleanup(() => { dwell.clear(); hold(); });
};
