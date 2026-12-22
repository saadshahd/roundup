import type { RailNode } from "@contracts/agent/RailNode";
import type { RailSection } from "./railStorage";
import { afterElseBefore } from "../keys/survivor";

const parentsOf = (nodes: readonly RailNode[], index: ReadonlyMap<string, number>): number[] => {
  const parent = Array<number>(nodes.length);

  for (let at = 0; at < nodes.length; at += 1) {
    const id = nodes[at]!.parent;

    parent[at] = id === null ? -1 : index.get(id) ?? -1;
  }

  return parent;
};

/** U5645: one revision's dense indices. Slot 0 holds roots; slot i + 1 holds node i's children.
 * The old 400-node layout read parent 160,400 times before section ancestry searches.
 * Source records stay intact; only structural fields are read while building this index. */
export const railTopology = (source: readonly RailNode[]) => {
  const nodes = [...source];
  const index = new Map<string, number>();

  for (let at = 0; at < nodes.length; at += 1) index.set(nodes[at]!.id, at);

  const parent = parentsOf(nodes, index);
  const children = Array<number>(nodes.length);

  for (let at = 0; at < nodes.length; at += 1) children[at] = at;

  children.sort((a, b) => parent[a]! - parent[b]! || nodes[a]!.order - nodes[b]!.order);

  const starts = Array<number>(nodes.length + 2).fill(0);

  for (const at of children) starts[parent[at]! + 2]! += 1;

  for (let at = 1; at < starts.length; at += 1) starts[at]! += starts[at - 1]!;

  const section: RailSection[] = [];
  const deferred: boolean[] = [];

  const visit = (at: number, rootSection: RailSection, above: boolean) => {
    const node = nodes[at]!;
    const later = above || (node.later === true && node.kind !== "extension");

    section[at] = rootSection;
    deferred[at] = later;

    for (let child = starts[at + 1]!; child < starts[at + 2]!; child += 1) visit(children[child]!, rootSection, later);
  };

  for (let root = 0; root < starts[1]!; root += 1) {
    const at = children[root]!;
    const node = nodes[at]!;
    visit(at, node.kind === "extension" ? "modes" : node.kind !== "agent" ? "workstreams" : node.mode_prompt?.trim() ? "modes" : "agents", false);
  }

  return { nodes, index, parent, children, starts, section, deferred };
};

export type RailTopology = ReturnType<typeof railTopology>;

export const inheritLater = (nodes: readonly RailNode[]): readonly RailNode[] => {
  if (!nodes.some(node => node.later === true)) return nodes;
  const byId = new Map(nodes.map(node => [node.id, node]));

  const deferred = (node: RailNode): boolean => {
    let at: RailNode | undefined = node;

    while (at !== undefined) {
      if (at.later === true && at.kind !== "extension") return true;
      at = at.parent === null ? undefined : byId.get(at.parent);
    }

    return false;
  };

  return nodes.map(node => node.later !== true && node.parent !== null && deferred(node) ? { ...node, later: true } : node);
};

export const isWorkstream = (node: RailNode): boolean => node.kind === "workstream";

/** U4547a, A7494a: a Mode is an Agent holding a nonblank Mode prompt, at the root or under its starter. */
export const isMode = (node: RailNode): boolean => node.kind === "agent" && !!node.mode_prompt?.trim();

/** U7594a: the rows whose fold arrow hides their children. */
export const isFoldable = (node: RailNode): boolean => isWorkstream(node) || node.kind === "group" || isMode(node);

/** U6119: an Agent whose parent is a Workstream is the Door's to handle, so it draws no unseen marker of its own. */
export const isWorkstreamChild = (nodes: readonly RailNode[], node: RailNode): boolean =>
  node.kind === "agent" && node.parent !== null && nodes.some((each) => each.id === node.parent && isWorkstream(each));

/** U145's resolution: `selected` when it is a Workstream, else the nearest Workstream above it, else `null`. */
export const resolvedWorkstream = (nodes: readonly RailNode[], selected: string | null): string | null => {
  const node = nodes.find((candidate) => candidate.id === selected);

  if (node === undefined) return null;

  return isWorkstream(node) ? node.id : node.parent === null ? null : resolvedWorkstream(nodes, node.parent);
};

export type RailSource = readonly RailNode[] | RailTopology;

export const indexed = (source: RailSource): RailTopology => "nodes" in source ? source : railTopology(source);

export const childrenOf = (tree: RailTopology, parent: number): number[] => tree.children.slice(tree.starts[parent + 1], tree.starts[parent + 2]);

/** The children of `parent` (`null` is the top level) by `order`. */
export const siblingsOf = (source: RailSource, parent: string | null): RailNode[] => {
  const tree = indexed(source);
  const at = parent === null ? -1 : tree.index.get(parent);

  return at === undefined ? [] : childrenOf(tree, at).map(child => tree.nodes[child]!);
};

/** The ids of every node above `id`, nearest first. */
export const ancestorsOf = (source: RailSource, id: string): string[] => {
  const tree = indexed(source);
  const ids: string[] = [];
  let at = tree.index.get(id);

  while (at !== undefined && tree.parent[at] !== -1) {
    at = tree.parent[at]!;
    ids.push(tree.nodes[at]!.id);
  }

  return ids;
};

/** RSW1: where the selection goes when row `gone` leaves, with `open` selected: `open` itself while it
 * stays in another Workstream than `gone`'s, else the next, else the previous, `kept` row of `order`
 * inside the Workstream of `gone`, that Workstream among them. `undefined` when `gone` has no
 * Workstream left above it. `nodes` is the tree as it stood before the removal. */
export const rowAfterRemoval = (nodes: readonly RailNode[], order: readonly string[], open: string | null, gone: string, kept: (id: string) => boolean): string | undefined => {
  const tree = railTopology(nodes);
  const above = ancestorsOf(tree, gone);
  const workstreams = new Set(nodes.flatMap(node => isWorkstream(node) ? [node.id] : []));

  if (open !== null && kept(open) && resolvedWorkstream(nodes, open) !== (above.find(id => workstreams.has(id)) ?? null)) return open;

  const home = above.find(id => workstreams.has(id) && kept(id));

  if (home === undefined) return undefined;

  return afterElseBefore(order, gone, id => kept(id) && (id === home || ancestorsOf(tree, id).includes(home))) ?? home;
};

/** RSW1, U358: where the selection goes once the `chosen` rows of `order` leave, asked with the rows
 * `kept`. It steps from the last chosen row of the open Workstream, else from the last chosen row. */
export const selectionAfterRemoval = (nodes: readonly RailNode[], order: readonly string[], open: string | null, chosen: readonly RailNode[]) => (kept: (id: string) => boolean): string | undefined => {
  const home = resolvedWorkstream(nodes, open);
  const inHome = chosen.filter(node => resolvedWorkstream(nodes, node.parent) === home);
  const last = Math.max(...(inHome.length ? inHome : chosen).map(node => order.indexOf(node.id)));
  const gone = order[last] ?? "";

  return rowAfterRemoval(nodes, order, open, gone, kept) ?? afterElseBefore(order, gone, kept);
};

/** Every node below `id`, each parent before its children. */
export const descendantsOf = (source: RailSource, id: string): RailNode[] => {
  const tree = indexed(source);
  const result: RailNode[] = [];

  const visit = (at: number) => {
    for (let child = tree.starts[at + 1]!; child < tree.starts[at + 2]!; child += 1) {
      const node = tree.children[child]!;

      result.push(tree.nodes[node]!);
      visit(node);
    }
  };

  const at = tree.index.get(id);

  if (at !== undefined) visit(at);

  return result;
};

/** Every Project node in Rail order, including children of collapsed Workstreams. */
export const railOrder = (source: RailSource): RailNode[] => {
  const tree = indexed(source);

  return siblingsOf(tree, null).flatMap(node => [node, ...descendantsOf(tree, node.id)]);
};


const lineOf = (byId: ReadonlyMap<string, RailNode>, id: string): string[] => {
  const ids: string[] = [];

  for (let at = byId.get(id); at !== undefined && ids.length <= byId.size; at = at.parent === null ? undefined : byId.get(at.parent)) ids.push(at.id);

  return ids;
};

export const quietWorkstreams = (nodes: readonly RailNode[], selected: string | null): ReadonlySet<string> => {
  const byId = new Map(nodes.map(node => [node.id, node]));
  const open = new Set(selected === null ? [] : lineOf(byId, selected));

  for (const node of nodes) if (node.kind === "agent" && (node.status?.kind === "needs-you" || node.status?.kind === "error")) for (const id of lineOf(byId, node.id)) open.add(id);

  return new Set(nodes.flatMap(node => isWorkstream(node) && !open.has(node.id) ? [node.id] : []));
};

export type Flips = ReadonlyMap<string, boolean>;

export const foldedRows = (auto: ReadonlySet<string>, flips: Flips): ReadonlySet<string> =>
  new Set([...auto, ...flips.keys()].filter(id => auto.has(id) !== (flips.get(id) === auto.has(id))));

export const liveFlips = (flips: Flips, auto: ReadonlySet<string>): Flips => {
  const live = new Map([...flips].filter(([id, was]) => was === auto.has(id)));

  return live.size === flips.size ? flips : live;
};

export const toggledFlips = (flips: Flips, id: string, auto: ReadonlySet<string>): Flips =>
  flips.get(id) === auto.has(id) ? new Map([...flips].filter(([each]) => each !== id)) : new Map([...flips, [id, auto.has(id)]]);

export const savedFlips = (nodes: readonly RailNode[], saved: readonly string[], selected: string | null): Flips => {
  const auto = quietWorkstreams(nodes, selected);

  return new Map(saved.flatMap(id => nodes.some(node => node.id === id && isFoldable(node)) ? [[id, auto.has(id)] as const] : []));
};
