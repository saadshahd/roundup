import { makeEventListener } from "@solid-primitives/event-listener";
import { ReducedMotionContext } from "../app/reducedMotion";
import { clearPress } from "./pressFeedback";
import { captureFocus } from "../keys/focus";
import { dropLine } from "./dropLine";
import { pointerSensor } from "./pointerSensor";
import { copy } from "./copy";
import { fixedSlots } from "./fixedSlots";
import { depthReading, isInPlace, isLegalIndex, legalGaps, resolveDrop, withDepth, type DropRules, type SortableDrop, type TreeRow } from "./treeDrop";
import { easingOut, glide, reorderMs, translateOf } from "./reorderMotion";
import "./sortable.css";
import { Accessibility, AutoScroller, Cursor, DragDropManager, Feedback, KeyboardSensor, PointerSensor, type DragEndEvent, type DragMoveEvent, type DragStartEvent, type Draggable, type DropAnimationFunction } from "@dnd-kit/dom";
import type { CollisionDetector, Data } from "@dnd-kit/abstract";
import { RestrictToHorizontalAxis } from "@dnd-kit/abstract/modifiers";
import { showPopover } from "@dnd-kit/dom/utilities";
import { effect } from "@dnd-kit/state";
import { isSortable, resolveSortableTransition, Sortable as LibrarySortable, type SortableInput } from "@dnd-kit/dom/sortable";
import { createContext, createEffect, createSignal, createMemo, flush, omit, onCleanup, onSettled, untrack, useContext } from "solid-js";
import type { JSX } from "@solidjs/web";

const ANSWER_WAIT_MS = 2500;

const ListContext = createContext<{ manager: DragDropManager; detect: CollisionDetector & { takes: (to: number) => boolean } }>();

type ExternalTarget = { element: HTMLElement; attribute?: string };

type External<T extends ExternalTarget> = {
  target: (id: string, x: number, y: number) => T | null;
  onDropOutside: (id: string, target: T) => void;
  attribute?: string;
};

type MoveAnswer = Promise<string | null | void> | void;

export type SortableMove = { id: string; parent: string | null; index: number };

type SortableTree = DropRules & {
  rows: readonly TreeRow[];
  indent: number;
  bounds?: () => { left: number; right: number } | undefined;
  inset: (element: HTMLElement) => number;
  onLift?: (id: string | null) => void;
  onMove: (move: SortableMove) => MoveAnswer;
  onPreview?: (drop: SortableDrop | null) => void;
  accepts?: (move: SortableMove) => boolean;
};

type RootProps<T extends ExternalTarget> = Omit<JSX.HTMLAttributes<HTMLDivElement>, "onDrag"> & {
  ids: readonly string[];
  onOrderChange?: ((ids: string[], moved: string) => MoveAnswer) | undefined;
  tree?: SortableTree | undefined;
  external?: External<T> | undefined;
  plain?: boolean;
  horizontal?: boolean;
  ref?: ((element: HTMLDivElement) => void) | undefined;
  docks?: readonly HTMLElement[] | undefined;
  onDrag?: ((active: boolean) => void) | undefined;
};

const swallowNextClick = (): void => {
  setTimeout(makeEventListener(window, "click", click => click.stopPropagation(), { capture: true, once: true }));
};

const stopLibrarySlides = (source: Draggable | null, tree: SortableTree | undefined) => {
  if (!tree) return;

  for (const draggable of source?.manager?.registry.draggables ?? []) if (isSortable(draggable)) draggable.sortable.transition = null;
};

const clippingBoxes = (rows: readonly Element[], stops: readonly (HTMLElement | undefined)[]): Set<HTMLElement> => {
  const clips = (value: string) => value === "hidden" || value === "clip";
  const boxes = new Set<HTMLElement>();

  for (const row of rows) {
    if (row.closest("[inert]")) continue;

    for (let box = row.parentElement; box && !stops.includes(box); box = box.parentElement) {
      const { overflowX, overflowY } = getComputedStyle(box);

      if ((clips(overflowX) || clips(overflowY)) && ![overflowX, overflowY].some(value => value === "auto" || value === "scroll")) boxes.add(box);
    }
  }

  return boxes;
};

const createStanding = () => {
  let stood: { previous: Element | null; next: Element | null; parent: Element | null } | null = null;
  let lifted: { element: Element; parent: ParentNode; before: ChildNode | null } | null = null;

  return {
    stand: (element: Element) => { stood = { previous: element.previousElementSibling, next: element.nextElementSibling, parent: element.parentElement }; },
    restore: (element: Element) => {
      if (!stood) return;
      const { previous, next, parent } = stood;

      if (previous && element.previousElementSibling !== previous) previous.insertAdjacentElement("afterend", element);
      else if (next && element.nextElementSibling !== next) next.insertAdjacentElement("beforebegin", element);
      else if (!previous && !next && parent) parent.appendChild(element);
    },
    forget: () => { stood = null; },
    lift: (element: Element | undefined) => {
      lifted = element?.parentNode ? { element, parent: element.parentNode, before: element.previousSibling } : null;
    },
    unmove: () => {
      const kept = lifted;

      lifted = null;

      if (!kept || kept.element.parentNode !== kept.parent || kept.element.previousSibling === kept.before) return;

      if (kept.before && kept.before.parentNode !== kept.parent) return;

      if (kept.before) kept.before.after(kept.element);
      else kept.parent.prepend(kept.element);
    },
  };
};

const createSlides = (options: { horizontal: () => boolean | undefined; reduced: () => boolean }) => {
  const slides = new WeakMap<Element, Animation>();
  const along = (shift: number) => `${options.horizontal() ? shift : 0}px ${options.horizontal() ? 0 : shift}px`;

  return {
    place: (rows: readonly { element: HTMLElement; shift: number }[], slide: boolean) => {
      const from = slide ? rows.map(({ element }) => {
        const now = translateOf(element);

        return options.horizontal() ? now.x : now.y;
      }) : [];

      const easing = slide ? easingOut() : "";
      const duration = slide ? reorderMs(document.documentElement) : 0;

      rows.forEach(({ element, shift }, at) => {
        slides.get(element)?.cancel();
        element.style.translate = shift ? along(shift) : "";

        if (slide && Math.abs(from[at]! - shift) >= 0.5 && !options.reduced()) slides.set(element, element.animate({ translate: [along(from[at]!), along(shift)] }, { duration, easing }));
      });
    },
    offsetTo: (element: HTMLElement, by: { x: number; y: number }, slide: boolean) => {
      const from = translateOf(element);

      slides.get(element)?.cancel();
      element.style.translate = by.x || by.y ? `${by.x}px ${by.y}px` : "";

      if (slide && Math.hypot(from.x - by.x, from.y - by.y) >= 0.5 && !options.reduced()) slides.set(element, element.animate({ translate: [`${from.x}px ${from.y}px`, `${by.x}px ${by.y}px`] }, { duration: reorderMs(document.documentElement), easing: easingOut() }));
    },
  };
};

const spoken = (keys: string) => ({
  screenReaderInstructions: { draggable: keys },
  announcements: {
    dragstart: () => copy.dragStarted,
    dragend: ({ canceled }: { canceled: boolean }) => canceled ? copy.dragCancelled : copy.dragEnded,
  },
});

const legality = (tree: SortableTree | undefined, source: Draggable | null): [(to: number) => boolean, (count: number) => boolean[]] => {
  if (!tree || !source) return [() => true, (count) => Array.from({ length: count }, () => true)];

  const id = String(source.id);
  const gaps = tree.takes ? legalGaps(tree.rows, tree, id) : null;

  return [(to) => isLegalIndex(tree, id, to), (count) => Array.from({ length: count }, (_, to) => gaps ? ((gaps[to >>> 5] ?? 0) >>> (to & 31) & 1) === 1 : true)];
};

const perLift = <K, T>(key: () => K, make: () => T) => {
  let last: K | undefined;
  let value: T | undefined;

  return () => {
    const now = key();

    if (value === undefined || now !== last) {
      last = now;
      value = make();
    }

    return value;
  };
};

const releasePresses = (element: Element | undefined) => {
  if (!element) return;
  clearPress(element);

  for (const control of element.querySelectorAll("[data-pressed]")) clearPress(control);
};

const posed = <T extends { index: number; shift: number }>(rows: T[], pose: number[]) => {
  for (const row of rows) row.shift = pose[row.index] ?? 0;

  return rows;
};

const Root = <T extends ExternalTarget>(props: RootProps<T>) => {
  const reduced = useContext(ReducedMotionContext) ?? (() => matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false);
  const rest = omit(props, "ids", "onOrderChange", "tree", "external", "plain", "horizontal", "ref", "docks", "onDrag", "children");
  let over: T | null = null;
  let list: HTMLDivElement | undefined;
  let stopTracking: (() => void) | undefined;
  let stopPointer: (() => void) | undefined;
  const slots = untrack(() => fixedSlots(props.horizontal ? "x" : "y", element => !!list?.contains(element) || !!props.docks?.some(dock => dock.contains(element)), !!props.tree));

  let commit: { start: number | null; run: () => MoveAnswer; key: string; undo: () => void; clear: () => void } | null = null;

  const hold = (next: NonNullable<typeof commit>) => {
    commit = next;
    setTimeout(() => { if (commit === next) { commit = null; next.run(); next.clear(); } }, 1000);
  };

  const shownOrder = createMemo(() => props.tree ? props.tree.rows.map(row => `${row.id}>${row.parent}`).join() : props.ids.join());
  const arrivals = new Set<() => void>();

  let refocus: HTMLElement | null = null;

  createEffect(shownOrder, () => {
    for (const arrive of arrivals) arrive();

    if (refocus?.isConnected && document.activeElement === document.body) refocus.focus();
    refocus = null;
  }, { defer: true });

  const { place, offsetTo } = createSlides({ horizontal: () => props.horizontal, reduced });

  let unclipped: readonly { box: HTMLElement; overflow: string }[] = [];

  const reclip = (these = unclipped) => {
    if (these !== unclipped) return;

    for (const { box, overflow } of these) box.style.overflow = overflow;
    unclipped = [];
  };

  const reclipAfterSlide = (these = unclipped) => setTimeout(() => reclip(these), reduced() ? 0 : reorderMs(document.documentElement));

  const unclip = (rows: readonly Element[]) => {
    reclip();
    const boxes = clippingBoxes(rows, [list, ...props.docks ?? []]);

    unclipped = [...boxes].map(box => ({ box, overflow: box.style.overflow }));

    for (const box of boxes) box.style.overflow = "visible";
  };

  const others = (source: Draggable | null) => isSortable(source) ? slots.rowsAtLift().flatMap((element, index) => index !== source.initialIndex && element instanceof HTMLElement ? [{ element, index }] : []) : [];

  const showDrop = (source: Draggable | null, to: number) => {
    const shifts = isSortable(source) ? slots.shifts(source.initialIndex, to) : null;
    const dragged = shifts ? others(source) : [];

    const these = unclipped;

    place(dragged.map(({ element, index }) => ({ element, shift: shifts![index] ?? 0 })), true);

    return {
      undo: () => { place(dragged.map(({ element }) => ({ element, shift: 0 })), true); reclipAfterSlide(these); },
      clear: () => { place(dragged.map(({ element }) => ({ element, shift: 0 })), false); reclip(these); },
    };
  };

  const commitDrop = (dragged: NonNullable<typeof commit>, row: HTMLElement, landed: { x: number; y: number }) => {
    const answer = dragged.run();
    let open = true;

    const end = (shown: boolean) => {
      if (!open) return;
      open = false;
      arrivals.delete(arrived);

      if (shown) { dragged.clear(); offsetTo(row, { x: 0, y: 0 }, false);

 return; }

      dragged.undo();
      offsetTo(row, { x: 0, y: 0 }, Math.hypot(landed.x, landed.y) > 1);
    };

    const arrived = () => end(true);

    flush();

    if (shownOrder() !== dragged.key) return end(true);
    arrivals.add(arrived);

    if (answer instanceof Promise) answer.then(reply => { if (reply) end(false); }, () => end(false));
    setTimeout(() => end(false), ANSWER_WAIT_MS);
  };

  const settle: DropAnimationFunction = async ({ source, feedbackElement, element, placeholder }) => {
    const dragged = commit;
    const duration = reduced() ? 0 : reorderMs(document.documentElement);
    const easing = easingOut();
    const home = () => (placeholder?.isConnected ? placeholder : element).getBoundingClientRect();

    const landing = () => {
      const box = home();

      if (dragged?.start == null) return { x: box.x, y: box.y };

      return props.horizontal ? { x: dragged.start, y: box.y } : { x: box.x, y: dragged.start };
    };

    commit = null;

    if (!(feedbackElement instanceof HTMLElement) || !feedbackElement.isConnected) { dragged?.run(); dragged?.clear();

 return; }

    const floating = feedbackElement;

    showPopover(floating);

    const resting = translateOf(floating);

    floating.setAttribute("data-dnd-dropping", "");
    floating.style.translate = `${resting.x}px ${resting.y}px`;
    await glide(floating, landing(), duration, easing);

    if (!dragged) {
      for (const animation of floating.getAnimations()) animation.cancel();
      floating.removeAttribute("data-dnd-dropping");
      floating.style.translate = "";

      return;
    }

    const now = floating.getBoundingClientRect(), spot = home(), copied = translateOf(placeholder?.isConnected ? placeholder : element);
    const landed = { x: now.x - spot.x + copied.x, y: now.y - spot.y + copied.y };
    let stop: (() => void) | undefined = undefined;

    stop = effect(() => {
      if (source.status !== "idle") return;
      stop?.();

      for (const animation of floating.getAnimations()) animation.cancel();
      floating.removeAttribute("data-dnd-dropping");
      offsetTo(floating, landed, false);
      setTimeout(() => commitDrop(dragged, floating, landed));
    });
  };

  let previewed: SortableDrop | null = null;
  let ownDepth = 0;

  const preview = (drop: SortableDrop | null) => {
    if (drop?.parent === previewed?.parent && drop?.index === previewed?.index && drop?.depth === previewed?.depth) return;

    previewed = drop;
    props.tree?.onPreview?.(drop);
  };

  const follow = (source: Draggable | null) => {
    let wasFar = false;
    let lastSlot = source && isSortable(source) ? source.initialIndex : -1;
    const rows = perLift(slots.rowsAtLift, () => others(source).map(({ element, index }) => ({ element, index, shift: 0 })));

    return (pose: number[]) => {
      const far = slots.isFar();
      const settled = slots.snappedTop() !== null ? slots.slot() : lastSlot;

      place(posed(rows(), pose), far !== wasFar || settled !== lastSlot);
      [lastSlot, wasFar] = [settled, far];
      const top = slots.snappedTop();

      if (picking && top !== null) line.ride(top);
      list?.setAttribute("data-sortable-index", String(slots.slot()));
      showPick(source);
    };
  };

  const grab = (source: Draggable, element: HTMLElement, tree: SortableTree | undefined) => {
    const duration = reduced() ? 0 : reorderMs(element);
    const easing = easingOut(element);

    for (const draggable of source.manager?.registry.draggables ?? []) {
      if (isSortable(draggable)) draggable.sortable.transition = { duration: draggable === source ? 0 : duration, easing };
    }

    ownDepth = tree ? withDepth(tree.rows).find(row => row.id === String(source.id))?.depth ?? 0 : 0;

    if (tree) {
      const frame = () => { painted = picked; latch = requestAnimationFrame(frame); };

      picking = true;
      openLine(element);
      showPick(source);
      latch = requestAnimationFrame(frame);
    }

    stopTracking = effect(() => {
      const position = source.manager?.dragOperation.position;

      if (!isSortable(source)) return;

      list?.setAttribute("data-sortable-index", String(slots.slot()));

      if (picking && position) line.ride(slots.snappedTop() ?? lineTop + position.current.y - position.initial.y);
    });
  };

  type Pick = { index: number; drop: SortableDrop };

  let picking = false;
  let picked: Pick | null = null;
  let painted: Pick | null = null;
  let latch = 0;
  const samePick = (a: Pick | null, b: Pick | null) => a === b || (!!a && !!b && a.index === b.index && a.drop.parent === b.drop.parent && a.drop.index === b.drop.index && a.drop.depth === b.drop.depth);

  const line = dropLine(offsetTo, () => ({ duration: reduced() ? 0 : reorderMs(document.documentElement), easing: easingOut() }));
  let lineStart = 0;
  let lineTop = 0;

  const drawPick = (pick: Pick | null) => {
    const x = pick && props.tree ? lineStart + (pick.drop.depth - ownDepth) * props.tree.indent : null;

    line.place(x, pick ? `${pick.index} ${pick.drop.depth} ${pick.drop.parent ?? ""}` : "");
  };

  const showPick = (source: Draggable | null) => {
    const tree = props.tree;

    if (!picking || !tree || !isSortable(source)) return;
    const id = String(source.id), index = slots.slot();
    const { rows, drop } = resolveDrop(tree, id, index, slots.level());
    const next = slots.isFar() || over || (!isInPlace(rows, id, drop) && tree.accepts?.({ id, parent: drop.parent, index: drop.index }) === false) ? null : { index, drop };

    line.steps(slots.steps());

    if (samePick(next, picked)) return;
    picked = next;
    drawPick(next);

    if (next) preview(next.drop);
  };

  const openLine = (row: HTMLElement) => {
    if (!props.tree) return;
    const box = row.getBoundingClientRect();

    lineStart = box.left + props.tree.inset(row);
    lineTop = box.top;
    line.open(box);
    line.ride(box.top);
  };

  const mark = (next: T | null) => {
    const attributeOf = (target: T | null) => target?.attribute ?? props.external?.attribute ?? "data-drop";

    if (next?.element !== over?.element) {
      if (over) over.element.removeAttribute(attributeOf(over));

      if (next) next.element.setAttribute(attributeOf(next), "");
    }

    over = next;
  };

  let stopRestoringFocus: (() => void) | undefined;

  const standing = createStanding();

  const clearPreview = () => {
    stopTracking?.();
    stopTracking = undefined;
    list?.removeAttribute("data-sortable-index");
    list?.style.removeProperty("--sortable-shift");
  };

  const onDragStart = (event: DragStartEvent) => {
    const tree = props.tree;
    const source = event.operation.source;
    const feedback = source?.manager?.registry.plugins.get(Feedback);

    if (feedback) feedback.dropAnimation = undefined;

    releasePresses(source?.element);

    previewed = null;
    refocus = null;
    clearPreview();
    stopPointer?.();

    if (tree && source) tree.onLift?.(String(source.id));
    flush();

    slots.allow(...legality(tree, source));
    standing.lift(source?.element);
    picking = false;
    picked = null;
    painted = null;
    cancelAnimationFrame(latch);

    stopPointer = slots.begin(source, event.operation.position.initial, event.operation.position.current, follow(source), tree && isSortable(source) ? depthReading(tree, String(source.id), window.innerWidth) : undefined);

    unclip(slots.rowsAtLift());

    if (source?.element instanceof HTMLElement) grab(source, source.element, tree);

    props.onDrag?.(true);
  };

  const onDragMove = (event: DragMoveEvent) => {
    const { source, position } = event.operation;

    const x = event.to?.x ?? position.current.x + (event.by?.x ?? 0);
    const y = event.to?.y ?? position.current.y + (event.by?.y ?? 0);

    slots.moved(x, y);

    if (!props.external || !source) return;
    mark(props.external.target(String(source.id), x, y));
    showPick(source);
  };

  const onDragEnd = (event: DragEndEvent) => {
    const source = event.operation.source;
    const outside = over;
    const far = slots.isFar();
    const shown = picked && (painted ?? picked);

    cancelAnimationFrame(latch);

    if (picking) line.close();
    picking = false;
    picked = null;
    painted = null;

    standing.unmove();

    clearPreview();
    stopPointer?.();
    stopPointer = undefined;

    mark(null);
    props.onDrag?.(false);

    const focus = captureFocus();
    const focusedEl = source?.element?.contains(document.activeElement) && document.activeElement instanceof HTMLElement ? document.activeElement : source?.element;

    if (source && focusedEl instanceof HTMLElement) {
      stopRestoringFocus?.();
      stopRestoringFocus = effect(() => {
        if (source.status !== "idle") return;
        queueMicrotask(() => {
          stopRestoringFocus?.();

          focus(() => { if (focusedEl.isConnected) focusedEl.focus(); });
          refocus = focusedEl;
        });
      });
    }

    const tree = props.tree;
    const point = event.operation.position.current;

    const index = isSortable(source) ? tree ? shown?.index ?? source.initialIndex : event.operation.shape?.initial.containsPoint(point) ? source.initialIndex : slots.slot() : null;

    const relax = () => {
      stopLibrarySlides(source, tree);
      tree?.onLift?.(null);

      place(others(source).map(({ element }) => ({ element, shift: 0 })), !tree);
      reclipAfterSlide();
    };

    const final = !tree || event.canceled || !isSortable(source) ? null
      : shown && { rows: withDepth(tree.rows), drop: shown.drop };

    previewed = null;
    tree?.onPreview?.(null);

    swallowNextClick();

    if (outside && source && props.external) {
      const feedback = source.manager?.registry.plugins.get(Feedback);

      if (feedback) feedback.dropAnimation = null;
    }

    if (event.canceled) { relax();

 return; }

    if (outside && source && props.external) {
      relax();
      props.external.onDropOutside(String(source.id), outside);

      return;
    }

    if (tree) {
      if (final && !isInPlace(final.rows, String(source?.id), final.drop)) {
        const run = () => {
          const answer = tree.onMove({ id: String(source?.id), parent: final.drop.parent, index: final.drop.index });

          tree.onLift?.(null);

          return answer;
        };

        if (isSortable(source)) hold({ start: slots.startAt(source.initialIndex, index ?? source.index), run, key: shownOrder(), ...showDrop(source, index ?? source.index) });
        else run();
      } else relax();

      return;
    }

    if (far || !isSortable(source) || source.initialIndex === index) { relax();

 return; }

    const order = [...props.ids];
    const [moved] = order.splice(source.initialIndex, 1);

    if (moved === undefined) { relax();

 return; }

    order.splice(index ?? source.initialIndex, 0, moved);
    const run = () => props.onOrderChange?.(order, String(source.id));

    hold({ start: slots.startAt(source.initialIndex, index ?? source.initialIndex), run, key: shownOrder(), ...showDrop(source, index ?? source.initialIndex) });
  };

  const manager = untrack(() => new DragDropManager({
    sensors: defaults => defaults.filter(sensor => sensor !== KeyboardSensor).map(sensor => sensor === PointerSensor ? pointerSensor() : sensor),
    modifiers: props.horizontal ? [RestrictToHorizontalAxis] : [],
    plugins: (defaults) => defaults.filter((plugin) => plugin !== Cursor && !(props.plain && plugin === Accessibility) && !(props.horizontal && plugin === AutoScroller)).map((plugin) => plugin === Accessibility ? Accessibility.configure(spoken(props.tree ? copy.dragKeysTree : copy.dragKeysList)) : plugin === Feedback ? Feedback.configure({ dropAnimation: settle }) : plugin === AutoScroller ? AutoScroller.configure({ threshold: { x: 0, y: 0.2 } }) : plugin),
  }));

  const context = { manager, detect: slots.detect };

  const stopMonitoring = [
    // listener-owner: the drag manager's monitor, not a DOM target; the cleanup below unsubscribes it.
    manager.monitor.addEventListener("beforedragstart", ({ operation: { source } }) => { if (isSortable(source) && source.element) standing.stand(source.element); }),
    // listener-owner: the drag manager's monitor, not a DOM target; the cleanup below unsubscribes it.
    manager.monitor.addEventListener("dragstart", onDragStart),
    // listener-owner: the drag manager's monitor, not a DOM target; the cleanup below unsubscribes it.
    manager.monitor.addEventListener("dragmove", (event) => flush(() => onDragMove(event))),
    // listener-owner: the drag manager's monitor, not a DOM target; the cleanup below unsubscribes it.
    manager.monitor.addEventListener("dragend", (event) => {
      const { source } = event.operation;

      if (isSortable(source) && source.element) standing.restore(source.element);
      flush(() => onDragEnd(event));
      standing.forget();
    }),
  ];

  onCleanup(() => { for (const stop of stopMonitoring) stop(); manager.destroy(); clearPreview(); stopPointer?.(); stopRestoringFocus?.(); mark(null); reclip(); cancelAnimationFrame(latch); line.remove(); });

  return <ListContext value={context}><div {...rest} ref={element => { list = element; props.ref?.(element); }} data-plain={props.plain ? "" : undefined} data-horizontal={props.horizontal ? "" : undefined}>{props.children}</div>{props.tree ? <div class="sortable-line" popover="manual" aria-hidden="true" ref={line.box}><div class="sortable-line-bar" ref={line.bar} /></div> : null}</ListContext>;
};

type ItemProps = Pick<SortableInput<Data>, "id" | "index" | "disabled"> & {
  fixed?: boolean;
  children: (parts: SortableParts) => JSX.Element;
};

export type SortableParts = {
  sortable: LibrarySortable;
  isDragging: () => boolean;
  ref: (element: Element | undefined) => void;
  handleRef: (element: Element | undefined) => void;
};

const Item = (props: ItemProps) => {
  const { manager, detect } = useContext(ListContext);
  const [dragging, setDragging] = createSignal(false);
  const fixed = untrack(() => props.fixed);

  const sortable: LibrarySortable = untrack(() => {
    const input: ConstructorParameters<typeof LibrarySortable>[0] = {
      id: props.id,
      index: props.index,
      disabled: props.disabled ?? false,
      transition: resolveSortableTransition({ duration: 0 }),
      collisionDetector: detect,
      accept: (): boolean => {
        const { source, activatorEvent } = manager.dragOperation;

        return activatorEvent instanceof KeyboardEvent || source?.id === props.id ? detect.takes(sortable.index) : true;
      },
      register: false,
      sensors: [pointerSensor()],
    };

    return new LibrarySortable(input, manager);
  });

  createEffect(() => [props.id, props.disabled ?? false] as const, ([id, disabled]) => { sortable.id = id; sortable.disabled = disabled; });
  createEffect(() => props.index, (index) => { sortable.index = index; });

  onSettled(() => {
    const stopDragging = effect(() => { setDragging(sortable.isDragging); });
    const unregister = sortable.register();

    return () => { stopDragging(); unregister(); };
  });

  return untrack(() => props.children({
    sortable,
    isDragging: dragging,
    ref: (element) => {
      if (!element) return;
      sortable.element = element;

      if (fixed) sortable.source = undefined;
    },
    handleRef: (handle) => { if (handle) sortable.handle = handle; },
  }));
};

export const Sortable = { Root, Item };
