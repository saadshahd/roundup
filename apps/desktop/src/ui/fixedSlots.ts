import { CollisionPriority, CollisionType, type CollisionDetector, type UniqueIdentifier } from "@dnd-kit/abstract";
import type { DragDropManager, Draggable, Droppable } from "@dnd-kit/dom";
import { isSortable } from "@dnd-kit/dom/sortable";
import { makeEventListener } from "@solid-primitives/event-listener";
import { scrollerOf } from "./scrollerOf";
import { depthSteps, stepLevel, type DepthReading, type DepthStep } from "./treeDrop";

const FAR_OUT_PX = 56;

const FAR_IN_PX = 40;

const STICKY_ROW_SHARE = 0.25;

const sourceAt = (at: number, from: number, to: number) => at === to ? from : at < to ? at < from ? at : at + 1 : at <= from ? at - 1 : at;

const fillShifts = (out: number[], { starts, sizes }: { starts: number[]; sizes: number[] }, from: number, to: number): number[] => {
  let cursor = starts[0]!;

  for (let at = 0; at < starts.length; at += 1) {
    const index = sourceAt(at, from, to);

    out[index] = cursor - starts[index]!;
    cursor += sizes[index]! + (starts[at + 1] === undefined ? 0 : starts[at + 1]! - starts[at]! - sizes[at]!);
  }

  return out;
};

const blend = (out: number[], lower: number[], upper: number[], from: number, share: number): number[] => {
  out.length = lower.length;

  for (let index = 0; index < lower.length; index += 1) out[index] = index === from ? 0 : lower[index]! + (upper[index]! - lower[index]!) * share;

  return out;
};

const anyUnmeasured = (droppables: Iterable<Droppable>, listed: (row: Droppable) => boolean, ids: Set<UniqueIdentifier>): boolean => {
  for (const row of droppables) if (listed(row) && !ids.has(row.id)) return true;

  return false;
};

const measureRows = (shown: readonly { id: UniqueIdentifier; element: Element }[], axis: "x" | "y", offsetOf: (scroller: Element | null) => number) => {
  const scroller = scrollerOf(shown[0]!.element);
  const shift = offsetOf(scroller);
  const homes = new Map<Element | null, Element | null>();

  const homeOf = (element: Element) => {
    const parent = element.parentElement;

    if (!homes.has(parent)) homes.set(parent, scrollerOf(element));

    return homes.get(parent) ?? null;
  };

  const start = axis === "x" ? "left" : "top";
  const length = axis === "x" ? "width" : "height";
  const starts: number[] = [];
  const sizes: number[] = [];
  const ids = new Set<UniqueIdentifier>();
  const elements: Element[] = [];
  let left = Infinity, top = Infinity, right = -Infinity, bottom = -Infinity;

  for (const row of shown) {
    const rect = row.element.getBoundingClientRect();
    const home = homeOf(row.element);
    const view = home?.getBoundingClientRect();

    left = Math.min(left, Math.max(rect.left, view?.left ?? -Infinity));
    top = Math.min(top, Math.max(rect.top, view?.top ?? -Infinity));
    right = Math.max(right, Math.min(rect.right, view?.right ?? Infinity));
    bottom = Math.max(bottom, Math.min(rect.bottom, view?.bottom ?? Infinity));
    starts.push(rect[start] + (home === scroller ? shift : 0));
    sizes.push(rect[length]);
    ids.add(row.id);
    elements.push(row.element);
  }

  return { starts, sizes, size: sizes[0]!, box: new DOMRect(left, top, right - left, bottom - top), ids, elements, scroller, offset: shift };
};

export const fixedSlots = (axis: "x" | "y", holds: (element: Element) => boolean, depth: boolean) => {
  type Lift = { starts: number[]; sizes: number[]; size: number; box: DOMRect; ids: Set<UniqueIdentifier>; elements: Element[]; scroller: Element | null; offset: number };

  type Row = { id: UniqueIdentifier; index: number; element: Element | undefined };

  const offset = (scroller: Element | null) => scroller ? (axis === "x" ? scroller.scrollLeft : scroller.scrollTop) : 0;
  let lift: Lift | null = null;
  let dragged: { id: UniqueIdentifier; from: number; at: number; manager: DragDropManager } | null = null;
  let slot = -1;
  let far = false;
  let pointer: { x: number; y: number } | null = null;
  let allowed = (_to: number): boolean => true;
  let allowedAll = (count: number): boolean[] => Array.from({ length: count }, () => true);
  let level = 0;
  let grabX = 0;
  let reading: DepthReading | undefined;
  let steps: { slot: number; lo: number; steps: DepthStep[] } | null = null;

  const listed = (row: Droppable): row is Droppable & Row => isSortable(row) && !!row.element && holds(row.element);

  const rowsOf = (): Row[] => [...dragged?.manager.registry.droppables ?? []].filter(listed);

  const unmeasured = (): boolean => anyUnmeasured(dragged?.manager.registry.droppables ?? [], listed, lift!.ids);

  let legal: boolean[] | null = null;
  let pinned = false;

  const legalAll = (count: number): boolean[] => {
    if (legal?.length !== count) {
      legal = allowedAll(count);
      pinned = legal.includes(false);
    }

    return legal;
  };

  const measure = (rows: readonly Row[]): Lift | null => {
    const shown = rows.filter((row): row is Row & { element: Element } => !!row.element).sort((a, b) => a.index - b.index);

    if (!shown.length) return null;

    return measureRows(shown, axis, offset);
  };

  const startOf = (from: number, to: number) => to <= from ? lift!.starts[to]! : lift!.starts[to]! + lift!.sizes[to]! - lift!.sizes[from]!;

  const shifts = (from: number, to: number, out: number[] = []): number[] | null => {
    if (!lift || from < 0 || to < 0 || to >= lift.starts.length || from >= lift.starts.length) return null;

    return fillShifts(out, lift, from, to);
  };

  const liftedMiddle = () => startOf(dragged!.from, dragged!.from) + lift!.sizes[dragged!.from]! / 2 + (axis === "x" ? pointer!.x : pointer!.y) - dragged!.at + offset(lift!.scroller) - lift!.offset;

  const repick = (): number => {
    const middle = liftedMiddle();
    const distance = (index: number) => Math.abs(startOf(dragged!.from, index) + lift!.sizes[dragged!.from]! / 2 - middle);
    const ok = legalAll(lift!.starts.length);
    let nearest = -1;

    for (let index = 0; index < ok.length; index += 1) if (ok[index] && (nearest < 0 || distance(index) < distance(nearest))) nearest = index;

    return nearest >= 0 && nearest !== slot && (!ok[slot] || distance(slot) - distance(nearest) > STICKY_ROW_SHARE * lift!.size) ? nearest : slot;
  };

  const update = () => {
    if (!dragged || !pointer) return;

    if (!lift || unmeasured()) {
      lift = measure(rowsOf());
      legal = null;
      steps = null;

      if (!lift) return;
    }

    const { x, y } = pointer;
    const { box } = lift;
    const gap = Math.hypot(Math.max(box.left - x, 0, depth && axis === "y" ? 0 : x - box.right), Math.max(box.top - y, 0, depth && axis === "x" ? 0 : y - box.bottom));

    far = far ? gap > FAR_IN_PX : gap > FAR_OUT_PX;

    slot = far ? dragged.from : repick();

    if (!reading) return;

    if (steps?.slot !== slot) {
      const { lo, hi } = reading.levels(slot);

      steps = { slot, lo, steps: depthSteps(grabX, reading.indent, lo, hi, reading.box) };
    }

    level = stepLevel(steps.steps, steps.lo, level, x);
  };

  const startAt = (from: number, to: number): number | null => {
    if (!lift || from < 0 || to < 0 || to >= lift.starts.length || from >= lift.starts.length) return null;

    return startOf(from, to) - offset(lift.scroller);
  };

  const snapped = () => !!lift && (legalAll(lift.starts.length), pinned);

  const lower: number[] = [];
  const upper: number[] = [];
  const posture: number[] = [];

  const pose = (): number[] | null => {
    if (!lift || !dragged || !pointer) return null;
    const { from } = dragged;

    if (far) {
      posture.length = lift.starts.length;

      return posture.fill(0);
    }

    if (snapped()) return posture.length = lift.starts.length, shifts(from, slot, posture);
    const centre = liftedMiddle();
    const count = lift.starts.length;
    const half = lift.sizes[from]! / 2;
    const slotAt = (to: number) => startOf(from, to) + half;
    let last = -1;

    for (let to = count - 1; to >= 0 && last < 0; to -= 1) if (slotAt(to) <= centre) last = to;

    const k = Math.max(0, Math.min(count - 2, last));
    const share = count < 2 ? 0 : Math.max(0, Math.min(1, (centre - slotAt(k)) / (slotAt(k + 1) - slotAt(k))));
    const next = Math.min(k + 1, count - 1);

    if (from < 0 || from >= count) return null;

    return blend(posture, fillShifts(lower, lift, from, k), fillShifts(upper, lift, from, next), from, share);
  };

  type Input = { droppable: Droppable; dragOperation: { source: Draggable | null; target: Droppable | null; activatorEvent: Event | null } };

  const hits = new Map<UniqueIdentifier, { id: UniqueIdentifier; value: number; type: CollisionType; priority: CollisionPriority }>();

  const choose = ({ droppable, dragOperation }: Input) => {
    const { source, target } = dragOperation;

    if (!isSortable(droppable) || !isSortable(source)) return null;
    const hit = hits.get(droppable.id) ?? { id: droppable.id, value: 1, type: CollisionType.Collision, priority: CollisionPriority.Normal };

    hits.set(droppable.id, hit);

    return (dragOperation.activatorEvent instanceof KeyboardEvent ? target?.id : source.id) === droppable.id ? hit : null;
  };

  // SAFETY: the library calls this with the DOM package's draggables and droppables, which is the `Input` it reads; its generic parameters only widen them.
  const detect = Object.assign(choose, { takes: (to: number) => allowed(to) }) as CollisionDetector & { takes: (to: number) => boolean };

  let posed: ((pose: number[]) => void) | undefined;

  const scrolled = () => {
    update();
    const now = pose();

    if (now) posed?.(now);
  };

  const at = (x: number, y: number) => {
    pointer = Object.assign(pointer ?? { x, y }, { x, y });
    scrolled();
  };

  const moved = (x: number, y: number) => { if (dragged) at(x, y); };

  return {
    detect,
    moved,
    allow: (ok: (to: number) => boolean, all: (count: number) => boolean[]) => { allowed = ok; allowedAll = all; legal = null; },
    isFar: () => far,
    slot: () => slot,
    snappedTop: (): number | null => dragged && snapped() ? startAt(dragged.from, slot) : null,
    level: () => level,
    steps: (): readonly DepthStep[] => steps?.steps ?? [],
    startAt,
    shifts,
    rowsAtLift: (): readonly Element[] => lift?.elements ?? [],
    begin: (source: Draggable | null, grab: { x: number; y: number }, current: { x: number; y: number }, onPose: (pose: number[]) => void, depth?: DepthReading) => {
      hits.clear();
      lift = null; far = false; pointer = null; dragged = null; slot = -1; posed = onPose; level = 0; grabX = grab.x; reading = depth; steps = null;

      if (!isSortable(source) || !source.manager) return () => undefined;
      dragged = { id: source.id, from: source.initialIndex, at: axis === "x" ? grab.x : grab.y, manager: source.manager };
      slot = source.initialIndex;
      lift = measure(rowsOf());
      pointer = { x: current.x, y: current.y };
      update();
      const stopScrolling = makeEventListener(window, "scroll", scrolled, { capture: true, passive: true });

      return () => {
        stopScrolling();
        posed = undefined;
      };
    },
  };
};
