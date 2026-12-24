import { durationMs, easingOut } from "../ui/reorderMotion";

export const byPointer = () => document.documentElement.dataset.input === "pointer";

const running = new WeakMap<Element, Animation>();

export const play = (element: Element, frames: Keyframe[], token: string): Animation | null => {
  running.get(element)?.cancel();

  const duration = durationMs(token);

  if (duration === 0 || !element.animate) return null;

  const animation = element.animate(frames, { duration, easing: easingOut() });

  running.set(element, animation);

  return animation;
};

export const slideFill = (from: Element, to: Element) => {
  const start = from.getBoundingClientRect();

  running.get(from)?.cancel();
  running.get(to)?.cancel();

  const end = to.getBoundingClientRect();

  if (end.width === 0) return;

  play(to, [{ transform: `translateX(${start.left - end.left}px) scaleX(${start.width / end.width})` }, { transform: "none" }], "--duration-reorder");
};

export const createCloseGap = (reduced: () => boolean) => {
  let places = new Map<string, number>();

  return (list: HTMLElement, elements: ReadonlyMap<string, HTMLElement>) => {
    const before = places;
    const shrank = [...before.keys()].some(path => !elements.has(path));

    places = new Map([...elements].map(([path, element]) => [path, element.offsetLeft]));

    if (before.size === 0) return;

    const overflows = list.scrollWidth > list.clientWidth;
    let furthest = 0;
    let last: Animation | null = null;

    for (const [path, element] of elements) {
      const was = before.get(path);

      if (was === undefined) play(element, [{ opacity: 0 }, { opacity: 1 }], "--duration-key");
      else if (shrank && !reduced()) {
        const now = getComputedStyle(element).transform;
        const moving = now === "" || now === "none" ? 0 : new DOMMatrixReadOnly(now).m41;
        const by = was + moving - element.offsetLeft;

        if (Math.abs(by) >= 0.5) {
          last = play(element, [{ transform: `translateX(${by}px)` }, { transform: "none" }], "--duration-layout") ?? last;
          furthest = Math.max(furthest, by);
        }
      }
    }

    if (!last || overflows) return;

    const room = `${furthest}px`;

    list.style.paddingInlineEnd = room;
    list.style.marginInlineEnd = `-${room}`;

    const clear = () => {
      if (list.style.paddingInlineEnd !== room) return;
      list.style.removeProperty("padding-inline-end");
      list.style.removeProperty("margin-inline-end");
    };

    void last.finished.then(clear, clear);
  };
};
