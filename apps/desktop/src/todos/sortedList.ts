import { captureFocus } from "../keys/focus";
import { createEffect, createMemo, createSignal, onCleanup, type Accessor } from "solid-js";
import type { TodoRow } from "@contracts/todo/TodoRow";
import type { Sortable } from "../ui/sortable";
import type { SortedRow } from "./OpenRow";
import type { Actor } from "@contracts/Actor";
import { sameOwner } from "../shelf/scope";
import { beforeOf, slideOf } from "./beforeOf";

type Parts = Parameters<Parameters<typeof Sortable.Item>[0]["children"]>[0];

export type HomeTarget = { element: HTMLElement; home: string | null };

export type OwnerTarget = { element: HTMLElement; attribute: string; owner: Actor | null };

/** A row's top on screen, any slide or drag offset in effect included: the offset parent of a nested row is its own Leaf, so `offsetTop` cannot tell where it is. */
const positionOf = (el: HTMLElement) => {
  const row = el.getBoundingClientRect();
  const box = row.width > 0 && row.height > 0 ? row : el.closest("[data-shelf-group]")?.querySelector(".shelf-group-head")?.getBoundingClientRect();

  return box && box.width > 0 && box.height > 0 ? { top: box.top, left: box.left } : undefined;
};

const restoreScroll = (saved: { element: HTMLElement; top: number; left: number }) => {
  saved.element.scrollTop = saved.top;
  saved.element.scrollLeft = saved.left;
};

const createSlides = (reducedMotion: Accessor<boolean>) => {
  const positions = new Map<number, { top: number; left: number }>();
  const animations = new Map<number, Animation>();

  const remember = (id: number, el: HTMLElement | undefined) => {
    const position = el && positionOf(el);

    if (position) positions.set(id, position);
  };

  const cancel = (id: number) => {
    animations.get(id)?.cancel();
    animations.delete(id);
  };

  return {
    remember,
    stop: () => {
      animations.forEach(animation => animation.cancel());
      animations.clear();
    },
    slide: (id: number, el: HTMLElement, instant: boolean) => {
      if (el.matches("[data-dnd-dragging], [data-dnd-dropping]")) {
        remember(id, el);

        return;
      }

      cancel(id);

      if ("getAnimations" in el) el.getAnimations().forEach((animation) => animation.cancel());

      const position = positionOf(el);
      const was = positions.get(id);

      if (!position) {
        positions.delete(id);

        return;
      }

      positions.set(id, position);

      if (was === undefined || instant || reducedMotion() || !("animate" in el)) return;
      const x = was.left - position.left;
      const y = was.top - position.top;

      if (Math.abs(x) < 1 && Math.abs(y) < 1) return;
      const animation = el.animate([{ transform: `translate(${x}px, ${y}px)`, opacity: 0.8 }, { transform: "none", opacity: 1 }], slideOf());

      animations.set(id, animation);
      animation.onfinish = () => { if (animations.get(id) === animation) animations.delete(id); };
    },
    keep: (ids: readonly number[]) => {
      for (const id of positions.keys()) if (!ids.includes(id)) {
        positions.delete(id);
        cancel(id);
      }
    },
  };
};

export const createSortedList = (source: {
  ids: Accessor<readonly number[]>;
  all: Accessor<readonly TodoRow[]>;
  call: (params: { id: number; before: number | null }) => Promise<string | null>;
  reducedMotion: Accessor<boolean>;
  reload: () => Promise<void>;
  home?: {
    target: (id: number, x: number, y: number) => HomeTarget | null;
    move: (id: number, home: string | null) => Promise<string | null>;
  };
  owner?: {
    target: (id: number, x: number, y: number) => OwnerTarget | null;
    assign: (id: number, owner: Actor | null) => Promise<string | null>;
  };
}) => {
  const frames = new Map<number, HTMLElement>();
  const buttons = new Map<number, HTMLButtonElement>();
  const fails = new Map<number, (message: string | null) => void>();
  const slides = createSlides(source.reducedMotion);
  let savedFocus: number | undefined;
  let savedPermission = captureFocus();
  let requestedFocus = captureFocus();
  let scroll: { element: HTMLElement; top: number; left: number } | null = null;
  onCleanup(slides.stop);
  let refocus: number | null = null;
  const focusTarget = (id: number) => buttons.get(id);
  let instantOrder: symbol | null = null;
  const [movedFocus, setMovedFocus] = createSignal<{ id: number; arrived: (todo: TodoRow) => boolean; element: HTMLElement; focus: ReturnType<typeof captureFocus> } | null>(null);

  const measure = () => {
    savedPermission = captureFocus();
    savedFocus = [...buttons].find(([, button]) => button === document.activeElement)?.[0];
    const area = frames.values().next().value?.closest<HTMLElement>(".shelf-area");

    scroll = area ? { element: area, top: area.scrollTop, left: area.scrollLeft } : null;
    frames.forEach((el, id) => slides.remember(id, el));
  };

  const settle = () => {
    const instant = instantOrder !== null;
    instantOrder = null;

    if (scroll) {
      restoreScroll(scroll);
      scroll = null;
    }

    for (const [id, el] of frames) slides.slide(id, el, instant);
    slides.keep(source.ids());

    if (refocus !== null) requestedFocus(() => focusTarget(refocus!)?.focus({ preventScroll: true }));
    else if (savedFocus !== undefined && (document.activeElement === document.body || document.activeElement === null)) savedPermission(() => buttons.get(savedFocus!)?.focus({ preventScroll: true }));
    savedFocus = undefined;

    refocus = null;
  };

  const placement = () => {
    const owners = new Map(source.all().map(todo => [todo.id, todo.owner] as const));

    return source.ids().map(id => `${id}:${owners.get(id)?.kind ?? ""}:${owners.get(id)?.id ?? ""}`).join();
  };

  const placed = createMemo(placement);

  createEffect((previous?: string) => {
    const next = placed();

    if (previous !== undefined) measure();

    return next;
  }, () => { queueMicrotask(settle); }, { defer: true });
  createEffect(source.reducedMotion, (reduced) => { if (reduced) frames.forEach((el) => "getAnimations" in el && el.getAnimations().forEach((animation) => animation.cancel())); }, { defer: true });
  createEffect(() => {
    const request = movedFocus();
    const moved = source.all().find((todo) => todo.id === request?.id);
    const ids = source.ids();

    return request && moved && request.arrived(moved) ? { request, ids } : null;
  }, (arrival) => {
    if (!arrival) return;
    const { request, ids } = arrival;

    setMovedFocus(null);
    queueMicrotask(() => {
      if (document.activeElement === document.body || document.activeElement === null) {
        const row = ids.includes(request.id) ? buttons.get(request.id) ?? document.querySelector<HTMLElement>(`[data-todo="${request.id}"] .row-head button`) : request.element;

        request.focus(() => {
          row?.focus();

          if (document.activeElement === document.body) request.element.querySelector<HTMLElement>(".shelf-group-control")?.focus();
        });
      }
    });
  });

  const move = async (id: number, to: number, ids = source.ids(), key: symbol | null = null) => {
    const focus = requestedFocus;
    const message = await source.call({ id, before: beforeOf(source.all(), ids, id, to) });

    fails.get(id)?.(message);

    if (message === null) {
      await source.reload();

      if (key !== null && instantOrder === key) {
        instantOrder = null;
        refocus = null;
      }
    }

    if (message !== null) {
      refocus = null;
      instantOrder = null;
      focus(() => focusTarget(id)?.focus());
    }
  };

  const step = (id: number, by: -1 | 1, ids = source.ids()) => {
    const to = ids.indexOf(id) + by;

    if (to < 0 || to >= ids.length) return;

    slides.stop();
    const key = Symbol();

    instantOrder = key;
    measure();
    requestedFocus = captureFocus();
    refocus = id;
    void move(id, to, ids, key);
  };

  return {
    stop: slides.stop,
    step,
    reorderTo: async (id: number, before: number | null) => {
      instantOrder = null;
      measure();
      requestedFocus = captureFocus();
      refocus = id;

      const message = await source.call({ id, before });

      fails.get(id)?.(message);

      if (message !== null) refocus = null; else await source.reload();

      return message;
    },
    show: (id: number, message: string | null) => fails.get(id)?.(message),
    order: (next: readonly string[], dragged?: string) => {
      const before = source.ids().map(String).filter(id => next.includes(id));
      const at = next.findIndex((id, index) => id !== before[index]);
      const moved = dragged ?? [next[at], before[at]].find((id) => id !== undefined && before.filter((other) => other !== id).join() === next.filter((other) => other !== id).join());

      if (moved === undefined) return;
      instantOrder = null;
      measure();
      requestedFocus = captureFocus();
      refocus = Number(moved);
      void move(refocus, next.indexOf(moved), before.map(Number));
    },
    external: source.home || source.owner ? {
      attribute: "data-todo-drop",
      target: (id: string, x: number, y: number): HomeTarget | OwnerTarget | null => source.home?.target(Number(id), x, y) ?? source.owner?.target(Number(id), x, y) ?? null,
      onDropOutside: (id: string, target: HomeTarget | OwnerTarget) => {
        const focus = captureFocus();
        const todo = Number(id);

        if ("owner" in target) {
          const owner = target.owner;

          setMovedFocus({ id: todo, arrived: (moved) => sameOwner(moved.owner, owner), element: target.element, focus });
          void source.owner!.assign(todo, owner).then((message) => {
            fails.get(todo)?.(message);

            if (message !== null) {
              setMovedFocus(null);
              focus(() => buttons.get(todo)?.focus());
            }
          });

          return;
        }

        setMovedFocus({ id: todo, arrived: (moved) => moved.home === target.home, element: target.element, focus });
        void source.home!.move(todo, target.home).then((message) => {
          fails.get(todo)?.(message);

          if (message !== null) setMovedFocus(null);

          if (document.activeElement === document.body || document.activeElement === null) focus(() => target.element.focus());
        });
      },
    } : undefined,
    row: (id: number, parts: Parts, ids: Accessor<readonly number[]> = source.ids): SortedRow => {
      let frame: HTMLElement | null = null;
      let button: HTMLButtonElement | null = null;

      return {
      frame: (el) => {
        if (el) {
          const outgoing = frames.get(id);
          slides.remember(id, outgoing);

          frame = el;
          frames.set(id, el);
          parts.ref(el);
        } else if (frames.get(id) === frame) {
          slides.remember(id, frame);
          frames.delete(id);
        }
      },
      button: (el) => {
        if (el) {
          button = el;
          buttons.set(id, el);
        } else if (buttons.get(id) === button) {
          buttons.delete(id);
          fails.delete(id);
        }
      },
      fail: (show) => fails.set(id, show),
      step: (by) => step(id, by, ids()),
      can: (by) => {
        const list = ids();
        const to = list.indexOf(id) + by;

        return list.includes(id) && to >= 0 && to < list.length;
      },
      key: (event) => {
        if (!event.altKey || (event.key !== "ArrowUp" && event.key !== "ArrowDown")) return;

        event.preventDefault();
        step(id, event.key === "ArrowUp" ? -1 : 1, ids());
      },
      };
    },
  };
};
