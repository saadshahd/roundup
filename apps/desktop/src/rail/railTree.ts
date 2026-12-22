import { debounce } from "@solid-primitives/scheduled";
import { createEffect, createMemo, createSignal, flush, untrack, type Accessor } from "solid-js";
import type { TreeItemData } from "@ui-sdk/solid/tree";
import type { RailNode as ProjectNode } from "@contracts/agent/RailNode";
import { KIND_ICON } from "../ink/kindIcon";
import type { ConnectedProject } from "../state/connectedProject";
import { saveViewer, viewer } from "../resize/viewer";
import { easingOut, reorderMs, translateOf } from "../ui/reorderMotion";
import { branchesOf, railItems } from "./collection";
import { copy } from "./copy";
import { foldIdOf, laterHead, layoutRail, type NodeRow, type RailRow } from "./layout";
import { isWorkstream, type RailTopology } from "../state/railTopology";
import { placeable, type PlaceNode } from "./placement";
import type { RailSection } from "../state/railStorage";
import type { RailState } from "../state/rail";

export const sections: { id: RailSection; label: string; icon: typeof KIND_ICON[keyof typeof KIND_ICON] }[] = [
  { id: "workstreams", label: copy.workstreamsHead, icon: KIND_ICON.workstream },
  { id: "modes", label: copy.modesHead, icon: KIND_ICON.mode },
  { id: "agents", label: copy.agentsHead, icon: KIND_ICON.agent },
];

type BandId = RailSection | "later";

export const bandOpen = (rail: Pick<RailState, "closedSections">, id: BandId): boolean => id === "later" ? viewer().later : !rail.closedSections().has(id);

export const setBandOpen = (rail: Pick<RailState, "setSectionOpen">, id: BandId, open: boolean) => id === "later" ? saveViewer({ later: open }) : rail.setSectionOpen(id, open);

export const laterCount = (tree: RailTopology): number => tree.nodes.filter((_, at) => laterHead(tree, at)).length;

export const laterBand = { id: "later" as const, label: copy.laterHead, icon: "clock" as const };

type Built = { basis: object; items: TreeItemData[]; shown: ReadonlySet<string> };

export const sameList = (a: readonly unknown[], b: readonly unknown[]) => a.length === b.length && a.every((each, at) => each === b[at]);

const sameNode = (a: ProjectNode, b: ProjectNode): boolean => {
  if (a === b) return true;
  // SAFETY: Object.keys of a RailNode lists its own fields, each a key of RailNode.
  const keys = Object.keys(a) as (keyof ProjectNode)[];

  return keys.length === Object.keys(b).length && keys.every(key => a[key] === b[key]);
};

type FoldRow = Extract<RailRow, { kind: "fold" }>;

const sameFold = (a: FoldRow, b: FoldRow): boolean => a.depth === b.depth && a.parent === b.parent && a.group === b.group && a.status === b.status && a.count === b.count && a.open === b.open && a.trail === b.trail;

const sameRow = (a: RailRow, b: RailRow): boolean => {
  if (a.kind === "node" && b.kind === "node") return sameNode(a.node, b.node) && a.depth === b.depth && a.children === b.children && a.trail === b.trail
    && (a.collapsed === null ? b.collapsed === null : b.collapsed !== null && sameList(a.collapsed.agents, b.collapsed.agents));

  return a.kind === "fold" && b.kind === "fold" && sameFold(a, b);
};

const cancelTranslates = (row: HTMLElement) => {
  for (const animation of row.getAnimations()) {
    const translating = animation instanceof CSSTransition ? animation.transitionProperty === "translate" : animation.effect instanceof KeyframeEffect && animation.effect.getKeyframes().some(frame => "translate" in frame);

    if (translating) animation.cancel();
  }
};

const createLiftMotion = (container: Accessor<HTMLElement | undefined>, lifted: Accessor<string | null>) => {
  let drawn = new Map<string, number>();
  const slides = new WeakMap<HTMLElement, Animation>();
  const rows = () => [...container()?.querySelectorAll<HTMLElement>(".rail-row[data-id]") ?? []];

  createEffect(lifted, () => { queueMicrotask(() => {
    const before = drawn;
    const reduced = matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;

    drawn = new Map();

    if (reduced || before.size === 0) return;

    const moving = rows().filter(row => "animate" in row && !row.matches("[data-dnd-dragging], [data-dnd-dropping]"));

    for (const row of moving) if (!row.style.translate) { slides.get(row)?.cancel(); cancelTranslates(row); }

    const tops = moving.map(row => row.getBoundingClientRect().top - translateOf(row).y);

    moving.forEach((row, at) => {
      const was = before.get(row.dataset.id!);
      const options = { duration: reorderMs(row), easing: easingOut(row) };

      if (was === undefined) row.animate({ opacity: [0, 1] }, options);
      else if (!row.style.translate && Math.abs(was - tops[at]!) >= 1) slides.set(row, row.animate({ translate: [`0 ${was - tops[at]!}px`, "0 0"] }, options));
    });
  }); }, { defer: true });

  return () => { drawn = new Map(rows().filter(row => !row.closest("[inert], [hidden]")).map(row => [row.dataset.id!, row.getBoundingClientRect().top])); };
};

export const createRailTree = (connected: ConnectedProject, unfolded: Accessor<ReadonlySet<string | null>>, container: Accessor<HTMLElement | undefined> = () => undefined) => {
  const { rail, now } = connected;
  const [lifted, setLifted] = createSignal<string | null>(null);
  const keepDrawn = createLiftMotion(container, lifted);
  const collapsed = rail.collapsed;
  const topology = rail.topology;
  const hasDeferred = createMemo(() => topology().deferred.includes(true));

  const presentSections = createMemo((): { id: BandId; label: string; icon: (typeof sections)[number]["icon"] | "clock" }[] => {
    const active = topology().section.filter((_, at) => !topology().deferred[at]);

    return [...sections.filter(section => active.includes(section.id)), ...(hasDeferred() ? [laterBand] : [])];
  });

  const stable = (previous: Map<string, RailRow> | undefined, row: RailRow): RailRow => {
    const kept = previous?.get(row.key);

    return kept && sameRow(kept, row) ? kept : row;
  };

  const sectionRows = createMemo<{ id: BandId; label: string; icon: (typeof sections)[number]["icon"] | "clock"; rows: RailRow[] }[]>(() => presentSections().map(section => ({
    ...section,
    rows: !bandOpen(rail, section.id) ? [] : layoutRail(topology(), { collapsed: lifted() === null ? collapsed() : new Set([...collapsed(), lifted()!]), unfolded: unfolded(), now: now(), selected: rail.selected() }, section.id),
  })));

  const rows = createMemo<RailRow[]>(previous => {
    const before = new Map(previous?.map(row => [row.key, row]));

    return sectionRows().flatMap(section => section.rows).map(row => stable(before, row));
  });

  // Solid 2's `createDeferred` lags only an async answer; a sync source it serves at once, so the task's wait is a debounce.
  const [lagging, setLagging] = createSignal(untrack(topology));
  const catchUp = debounce((next: ReturnType<typeof topology>) => setLagging(next), 0);

  createEffect(topology, next => { catchUp(next); });

  const [keyed, setKeyed] = createSignal<object | null>(null);

  const settleItems = () => {
    setKeyed(topology());
    flush();
  };

  const showing = (): ReadonlySet<string> => new Set([...presentSections().map(section => `section:${section.id}`), ...rows().map(row => row.kind === "node" ? row.node.id : row.key)]);

  const putOff = (previous: Built, live: ReadonlySet<string>): boolean => {
    const drawn = previous.shown;

    if (lagging() === topology() || keyed() === topology()) return false;

    return drawn.size === live.size && [...live].every(value => drawn.has(value));
  };

  const basis = createMemo(() => {
    const selected = rail.selected();
    const chosen = selected === null ? undefined : topology().nodes[topology().index.get(selected) ?? -1];
    const parent = chosen?.parent == null ? undefined : topology().nodes[topology().index.get(chosen.parent) ?? -1];
    const foldId = chosen && parent ? foldIdOf(chosen, parent.id, { collapsed: collapsed(), unfolded: unfolded(), now: now() }) : null;

    return { topology: topology(), selected, closedFold: foldId !== null && !unfolded().has(foldId) ? foldId : null };
  }, { equals: (a, b) => a.topology === b.topology && a.selected === b.selected && a.closedFold === b.closedFold });

  /**
   * Section items share the tree's keyboard walk and add one semantic level above their rows.
   * U3800g: a move shows the same rows in a new order, so the items are rebuilt a task after the redraw: the tree's basis for every row is the larger part of that redraw.
   * A redraw that shows a row more or a row fewer, as an add, a removal or a fold that opens or closes does, is built at once, and so is the tree a key press finds (`settleItems`).
   * A redraw that leaves the basis as it was keeps the items, so the tree does not recompute its basis.
   */
  const built = createMemo<Built>(previous => {
    const live = showing();

    if (previous && putOff(previous, live)) return previous;
    const current = basis();

    if (previous?.basis === current) return { ...previous, shown: live };

    const allUnfolded = new Set([...current.topology.index.keys()].flatMap(id => [id, `internal:${id}`]));

    if (current.closedFold !== null) allUnfolded.delete(current.closedFold);

    const items = presentSections().map(section => ({
      value: `section:${section.id}`, label: section.label,
      children: railItems(layoutRail(current.topology, { collapsed: new Set(), unfolded: allUnfolded, now: untrack(now), selected: current.selected }, section.id)),
    }));

    return { basis: current, items, shown: live };
  });

  const items = createMemo(() => built().items);

  const branches = createMemo<ReadonlySet<string>>(() => new Set(branchesOf(items())));

  const expanded = createMemo<string[]>(() => branchesOf(items()).filter(id => {
    if (id === "section:later") return viewer().later;
    const section = sections.find(section => `section:${section.id}` === id);

    return section ? !rail.closedSections().has(section.id) : id.startsWith("fold:") ? unfolded().has(id.slice(5)) : !collapsed().has(id);
  }), { equals: sameList });

  const nodeRows = createMemo(() => rows().filter((row): row is NodeRow => row.kind === "node"));
  const nodeIds = createMemo(() => nodeRows().map((row) => row.node.id));
  const indexOf = createMemo(() => new Map(nodeIds().map((id, at) => [id, at])));
  const treeRows = createMemo(() => nodeRows().map((row) => ({ id: row.node.id, parent: topology().nodes[topology().parent[topology().index.get(row.node.id)!] ?? -1]?.id ?? null })));
  const byKey = createMemo(() => new Map(rows().map((row) => [row.key, row])));

  let placed: { from: ReturnType<typeof topology>; map: Map<string, PlaceNode> } | undefined;

  const placeNodes = () => {
    if (placed?.from !== topology()) placed = { from: topology(), map: new Map(rail.nodes.flatMap((node): [string, PlaceNode][] => node.kind === "extension" ? [] : [[node.id, { id: node.id, kind: node.kind, parent: node.parent }]])) };

    return placed.map;
  };

  const dropRules = {
    nests: (id: string) => rows().some((row) => row.kind === "node" && row.node.id === id && isWorkstream(row.node) && row.collapsed === null),
    takes: (id: string, parent: string | null) => placeable(placeNodes(), id, parent),
    onLift: (id: string | null) => { keepDrawn(); setLifted(id); },
  };

  return { topology, sectionRows, rows, items, settleItems, branches, expanded, nodeRows, nodeIds, indexOf, treeRows, byKey, lifted, dropRules };
};
