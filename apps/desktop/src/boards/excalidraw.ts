import * as v from "valibot";
import type { BoardItem } from "@contracts/board/BoardItem";
import type { BoardOp } from "@contracts/board/BoardOp";
import type { GeometryValue } from "@contracts/board/GeometryValue";

export type BoardElement = {
  id: string;
  type: string;
  version: number;
  isDeleted?: boolean | undefined;
  locked?: boolean | undefined;
  x: number;
  y: number;
  width?: number | undefined;
  height?: number | undefined;
  points?: readonly (readonly [number, number])[] | undefined;
  text?: string | undefined;
  strokeColor?: string | undefined;
  customData?: { owner?: string | undefined; lockedBy?: string | null | undefined } | undefined;
};

export type ElementSkeleton = {
  id: string;
  type: "freedraw" | "rectangle" | "arrow" | "text" | "ellipse";
  x: number;
  y: number;
  width?: number;
  height?: number;
  points?: [number, number][];
  text?: string;
  strokeColor?: string;
  locked?: boolean;
  customData: { owner: string; lockedBy: string | null };
};

const FORK_TOKENS = ["--fork-accent", "--fork-blue", "--fork-green", "--fork-amber", "--fork-violet"] as const;

const numberSchema = v.number();

const numberListSchema = v.array(v.nullable(v.number()));

const measure = (value: GeometryValue | undefined, fallback: number): number => {
  const parsed = v.safeParse(numberSchema, value);

  return parsed.success ? parsed.output : fallback;
};

const flatNumbers = (value: GeometryValue | undefined): number[] => {
  const parsed = v.safeParse(numberListSchema, value);

  if (!parsed.success) return [];

  return parsed.output.filter((each): each is number => each !== null);
};

const pointPairs = (value: GeometryValue | undefined): [number, number][] => {
  const flat = flatNumbers(value);

  return flat.flatMap((x, at) => {
    if (at % 2 !== 0) return [];

    const y = flat[at + 1];

    return y === undefined ? [] : [[x, y]];
  });
};

export const actorColours = (root: Element, agentIds: readonly string[]): Map<string, string> => {
  const style = getComputedStyle(root);
  const text = style.getPropertyValue("--text").trim() || "#eeeeee";

  const palette = FORK_TOKENS.flatMap(token => {
    const value = style.getPropertyValue(token).trim();

    return value ? [value] : [];
  });

  const fallback = palette.length > 0 ? palette : ["#fc6a3e", "#4f97fc", "#3dd68c", "#ffca16", "#a78bfa"];
  const map = new Map<string, string>([["you", text]]);

  agentIds.forEach((id, index) => {
    map.set(id, fallback[index % fallback.length] ?? "#fc6a3e");
  });

  return map;
};

export const itemToSkeleton = (item: BoardItem, user: string, colour: string): ElementSkeleton => {
  const owner = item.owner?.id ?? user;
  const lockedBy = item.locked_by?.id ?? null;

  const base = {
    id: item.id,
    x: item.x ?? 0,
    y: item.y ?? 0,
    strokeColor: colour,
    locked: lockedBy !== null,
    customData: { owner, lockedBy },
  };

  if (item.kind === "stroke") {
    const pts = pointPairs(item.geometry.points);

    return { ...base, type: "freedraw", points: pts.length > 0 ? pts : [[0, 0]] };
  }

  if (item.kind === "arrow") {
    const to = flatNumbers(item.geometry.to);

    return { ...base, type: "arrow", points: [[0, 0], [to[0] ?? 60, to[1] ?? 0]] };
  }

  if (item.kind === "text") return { ...base, type: "text", text: item.text ?? "" };

  if (item.kind === "dot") {
    const r = measure(item.geometry.r, 4);

    return { ...base, type: "ellipse", width: r * 2, height: r * 2 };
  }

  return { ...base, type: "rectangle", width: measure(item.geometry.w, 80), height: measure(item.geometry.h, 50) };
};

export const elementToItem = (element: BoardElement): BoardItem => {
  const base = { id: element.id, x: element.x, y: element.y };

  if (element.type === "freedraw") {
    const flat = (element.points ?? []).flatMap(([px, py]) => [px, py]);

    return { ...base, kind: "stroke", geometry: { points: flat } satisfies Record<string, GeometryValue>, text: null };
  }

  if (element.type === "arrow" || element.type === "line") {
    const end = element.points?.at(-1) ?? [element.width ?? 60, element.height ?? 0];

    return { ...base, kind: "arrow", geometry: { from: [0, 0], to: [end[0], end[1]] } satisfies Record<string, GeometryValue>, text: null };
  }

  if (element.type === "text") return { ...base, kind: "text", geometry: {} satisfies Record<string, GeometryValue>, text: element.text ?? "" };

  if (element.type === "ellipse") {
    const r = Math.max(4, Math.round((element.width ?? 8) / 2));

    return { ...base, kind: "dot", geometry: { r } satisfies Record<string, GeometryValue>, text: null };
  }

  return {
    ...base,
    kind: "rect",
    geometry: { w: element.width ?? 80, h: element.height ?? 50 } satisfies Record<string, GeometryValue>,
    text: null,
  };
};

export type DiffResult = {
  ops: BoardOp[];
  refusedBy: string | null;
};

const moved = (previous: BoardItem, next: BoardElement): boolean => Math.abs((previous.x ?? 0) - next.x) > 0.5 || Math.abs((previous.y ?? 0) - next.y) > 0.5;

const foreignHolder = (item: BoardItem, user: string): string | null => {
  const holder = item.locked_by?.id ?? null;

  return holder !== null && holder !== user ? holder : null;
};

const diffOne = (prior: BoardItem | undefined, element: BoardElement, user: string): DiffResult => {
  if (element.isDeleted) {
    if (!prior) return { ops: [], refusedBy: null };

    const foreign = foreignHolder(prior, user);

    return foreign !== null ? { ops: [], refusedBy: foreign } : { ops: [{ op: "delete", id: element.id }], refusedBy: null };
  }

  if (!prior) return { ops: [{ op: "add", item: elementToItem(element) }], refusedBy: null };

  const foreign = foreignHolder(prior, user);
  const locked = Boolean(element.locked);

  if (foreign !== null) return { ops: [], refusedBy: moved(prior, element) || !locked ? foreign : null };

  const ops: BoardOp[] = [];
  const wasLocked = (prior.locked_by?.id ?? null) !== null;

  if (locked && !wasLocked) ops.push({ op: "lock", id: element.id });

  if (!locked && wasLocked) ops.push({ op: "unlock", id: element.id });

  if (moved(prior, element)) ops.push({ op: "move", id: element.id, x: element.x, y: element.y });

  return { ops, refusedBy: null };
};

export const diffElements = (previous: readonly BoardItem[], next: readonly BoardElement[], user: string): DiffResult => {
  const byId = new Map(previous.map(item => [item.id, item]));
  const seen = new Set<string>();
  const ops: BoardOp[] = [];
  let refusedBy: string | null = null;

  for (const element of next) {
    const prior = byId.get(element.id);

    if (prior) seen.add(element.id);

    const step = diffOne(prior, element, user);

    ops.push(...step.ops);
    refusedBy ??= step.refusedBy;
  }

  for (const prior of previous) {
    if (seen.has(prior.id)) continue;

    const foreign = foreignHolder(prior, user);

    if (foreign !== null) refusedBy ??= foreign;
    else ops.push({ op: "delete", id: prior.id });
  }

  return { ops, refusedBy };
};
