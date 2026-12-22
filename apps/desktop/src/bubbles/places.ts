import { plainFailure } from "../app/refusalCopy";
import { isDoor } from "../state/doorNode";
import * as v from "valibot";
import { flush } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { ancestorsOf } from "../state/railTopology";

export type Place = { x: number; y: number; w: number; h: number; min: boolean; name?: string | undefined; restore?: Rect | undefined };

export type Rect = { x: number; y: number; w: number; h: number };

/** One space step (`--space-4`) is what an arrow key moves or resizes a bubble by. */
export const STEP = 16;

/** A bubble's padding (`--space-3`), and its header row and gap (`--space-5`, `--space-2`), in px. */
const PADDING = 12;

const HEADER = 24 + 8;

/** A bubble keeps extent for 24 columns by 6 rows of the default text, its chrome included. */
export const MIN_WIDTH = 24 * 8 + 2 * PADDING;

export const MIN_HEIGHT = 6 * 17 + 2 * PADDING + HEADER;

export type Extent = { width: number; height: number };

const FALLBACK_EXTENT: Extent = { width: 800, height: 600 };

export const extentOf = (host: HTMLElement | undefined): Extent => {
  const box = host?.getBoundingClientRect();

  return box && box.width > 0 && box.height > 0 ? { width: box.width, height: box.height } : FALLBACK_EXTENT;
};

const between = (low: number, high: number, value: number): number => Math.max(low, Math.min(high, value));

export const clamped = (place: Place, extent: Extent): Place => {
  const w = between(Math.min(MIN_WIDTH, extent.width), extent.width, place.w);
  const h = between(Math.min(MIN_HEIGHT, extent.height), extent.height, place.h);

  return { ...place, w, h, x: between(0, extent.width - w, place.x), y: between(0, extent.height - h, place.y) };
};

export const ZONES = [
  { name: "n", sx: 0, sy: -1, cursor: "ns-resize" },
  { name: "s", sx: 0, sy: 1, cursor: "ns-resize" },
  { name: "w", sx: -1, sy: 0, cursor: "ew-resize" },
  { name: "e", sx: 1, sy: 0, cursor: "ew-resize" },
  { name: "nw", sx: -1, sy: -1, cursor: "nwse-resize" },
  { name: "se", sx: 1, sy: 1, cursor: "nwse-resize" },
  { name: "ne", sx: 1, sy: -1, cursor: "nesw-resize" },
  { name: "sw", sx: -1, sy: 1, cursor: "nesw-resize" },
] as const;

export type Zone = (typeof ZONES)[number];

export const resizedAbout = (from: Place, zone: Pick<Zone, "sx" | "sy">, dx: number, dy: number, extent: Extent): Place => {
  const w = from.w + 2 * zone.sx * dx;
  const h = from.h + 2 * zone.sy * dy;

  return clamped({ ...from, w, h, x: from.x + from.w / 2 - Math.max(w, 0) / 2, y: from.y + from.h / 2 - Math.max(h, 0) / 2 }, extent);
};

const fillOf = (extent: Extent): Rect => {
  const gap = Math.min(STEP, extent.width / 2, extent.height / 2);

  return { x: gap, y: gap, w: extent.width - 2 * gap, h: extent.height - 2 * gap };
};

export const isFilled = (place: Place, extent: Extent): boolean => {
  const fill = fillOf(extent);

  return place.x === fill.x && place.y === fill.y && place.w === fill.w && place.h === fill.h;
};

export const toggledFill = (place: Place, extent: Extent): Place => {
  if (!isFilled(place, extent)) return { ...place, ...fillOf(extent), restore: { x: place.x, y: place.y, w: place.w, h: place.h } };

  if (place.restore === undefined) return place;

  const { restore, ...rest } = place;

  return clamped({ ...rest, ...restore }, extent);
};

const INSET = 96;

/** Outside breathing room is three `--space-6` steps per side, shrinking at the existing minimum. */
export const defaultPlace = (extent: Extent): Place => {
  const w = Math.min(extent.width, Math.max(MIN_WIDTH, extent.width - 2 * INSET));
  const h = Math.min(extent.height, Math.max(MIN_HEIGHT, extent.height - 2 * INSET));

  return { x: (extent.width - w) / 2, y: (extent.height - h) / 2, w, h, min: false };
};

const placesSchema = v.record(v.string(), v.object({ x: v.number(), y: v.number(), w: v.number(), h: v.number(), min: v.boolean(), name: v.optional(v.string()), restore: v.optional(v.object({ x: v.number(), y: v.number(), w: v.number(), h: v.number() })) }));

/** The places live for the Daemon's life: they survive a webview reload in this window's session storage. */
export const placesStorage = (path: string) => {
  const key = `roundup:bubble-places:${path}`;

  return {
    read: (): Record<string, Place> => {
      try {
        const parsed = v.safeParse(placesSchema, JSON.parse(window.sessionStorage.getItem(key) ?? "null"));

        return parsed.success ? parsed.output : {};
      } catch {
        return {};
      }
    },
    write: (places: Record<string, Place>): string | null => {
      try {
        window.sessionStorage.setItem(key, JSON.stringify(places));

        return null;
      } catch (error) {
        return error instanceof Error ? plainFailure(error) : String(error);
      }
    },
    clear: (): void => {
      try {
        window.sessionStorage.removeItem(key);
      } catch {
        // Unavailable storage holds nothing to clear.
      }
    },
  };
};

const boxesOf = (elements: Iterable<Element>): DOMRect[] => [...elements].flatMap(element => {
  const box = element.getBoundingClientRect();

  return box.width > 0 && box.height > 0 ? [box] : [];
});

export const clearances = (parent: Element | null | undefined) => {
  const below = [...parent?.querySelectorAll(".hint-line, .resource-strip, .thread-composer") ?? []];
  const controls = [...parent?.querySelectorAll(".resource-agent, .terminal-tabs") ?? []].filter(element => element.querySelector("button, input, [role=tab]"));

  return {
    boxes: (): DOMRect[] => {
      const boxes = boxesOf(controls);

      return boxes.length ? boxes : boxesOf(below);
    },
    watched: [...controls, ...below],
  };
};

/** Whether `parent` holds a bar other than `bar`, or watched edges other than `edges`: only then must the layer measure again. Never measures. */
export const arrived = (parent: Element | null | undefined, bar: Element | undefined, edges: readonly Element[]): boolean => {
  const { watched } = clearances(parent);

  return (parent?.querySelector(".resource-agent") ?? undefined) !== bar || watched.length !== edges.length || watched.some((edge, index) => edge !== edges[index]);
};

export const reconciledPlaces = (
  prior: Record<string, Place>,
  shown: readonly TerminalInfo[],
  options: { folds: boolean; selecting: boolean; fresh: () => Place },
) => {
  const missing = shown.filter(terminal => prior[terminal.id] === undefined);

  const visible = shown.flatMap(terminal => {
    const place = prior[terminal.id];

    return place && !place.min ? [{ id: terminal.id, place }] : [];
  });

  const next = { ...prior };
  const latest = options.folds ? undefined : visible.at(-1)?.id ?? missing.at(-1)?.id;

  for (const terminal of missing) next[terminal.id] = { ...options.fresh(), min: options.selecting || terminal.id !== latest };

  for (const { id, place } of visible) next[id] = { ...place, min: id !== latest };

  return next;
};

export const shownFor = (terminals: readonly TerminalInfo[], nodes: readonly RailNode[], selected: string | null): TerminalInfo[] => {
  if (selected === null) return [];

  const panes = new Set(nodes.flatMap((node) => !isDoor(node) || node.terminal_id === null ? [] : [node.terminal_id]));
  const owners = new Set([selected, ...ancestorsOf(nodes, selected).filter((id) => nodes.find((node) => node.id === id)?.kind === "workstream")]);

  return terminals.filter((terminal) => terminal.owner !== null && owners.has(terminal.owner) && !panes.has(terminal.id)).toSorted((a, b) => Number(a.id) - Number(b.id));
};

export const nameOf = (terminal: TerminalInfo): string => terminal.title?.trim() || terminal.program;

export const REVEAL_BUBBLE = "roundup:reveal-bubble";

/** Show a Terminal as its Switcher entry does: select its owner (the Project root when the Project owns it), then reveal its bubble. The owner has seen its status then, so it leaves the attention list. */
export const revealTerminal = (rail: { select(id: string | null): void; dismiss(terminal: TerminalInfo): void }, project: string, terminal: TerminalInfo): void => {
  rail.dismiss(terminal);
  rail.select(terminal.owner === project ? null : terminal.owner);
  // The Bubble is listed once the selection settles; the reveal reads that list.
  flush();
  window.dispatchEvent(new CustomEvent(REVEAL_BUBBLE, { detail: terminal.id }));
};

export const shownName = (terminal: TerminalInfo, place: Place | undefined): string => place?.name || nameOf(terminal);
