import type { Kind } from "@contracts/Kind";
import type { RailNode } from "@contracts/agent/RailNode";
import type { RailSection } from "../state/railStorage";
import { descendantsOf, indexed, isFoldable, isMode, isWorkstream, type RailSource, type RailTopology } from "../state/railTopology";
import { statusOf } from "./attention";
import { byUrgency } from "../ink/glyph";
import { trailWith } from "../ui/TreeView";

const IDLE_FOLD_MS = 60_000;

/** U403: what a folded Workstream shows at its right: the Kinds of the Agents below it, most urgent first, whose length is the Agent count. */
export type Collapsed = { agents: readonly Kind[] };

export type RailRow =
  | { kind: "node"; key: string; depth: number; node: RailNode; collapsed: Collapsed | null; trail: number; /** Rows of its own children follow it (U402): its trunk drops from its mark. */ children: boolean }
  | { kind: "fold"; key: string; depth: number; parent: string; group: "idle" | "internal"; status: Kind; count: number; open: boolean; trail: number };

export type NodeRow = Extract<RailRow, { kind: "node" }>;

export type RailView = {
  collapsed: ReadonlySet<string>;
  /** Workstreams whose idle branch the user opened. */
  unfolded: ReadonlySet<string | null>;
  now: number;
  /** U6238a: the selected row; a closed fold never holds it. */
  selected?: string | null;
};

export { isMode };

/** U403: the Kinds of the Agents below `id`, most urgent first. */
export const agentKindsBelow = (source: RailSource, id: string, dismissed: (node: RailNode) => boolean = () => false, settled: (node: RailNode) => boolean = () => false): Kind[] =>
  byUrgency(descendantsOf(source, id).flatMap((node) => (node.kind === "agent" && node.alert_level !== "quiet" && node.status && !dismissed(node) && !settled(node) ? [node.status.kind] : [])));

const isFoldedAgent = (node: RailNode, view: RailView): boolean =>
  node.kind === "agent" &&
  (node.status?.kind === "done" || node.status?.kind === "idle" && view.now - node.status.since >= IDLE_FOLD_MS);

/** The id of the fold branch a Workstream's child belongs to, when the Workstream folds it. */
export const foldIdOf = (node: RailNode, parentId: string | null, view: RailView): string | null =>
  node.kind === "agent" && node.visibility === "internal" ? `internal:${parentId}` : isFoldedAgent(node, view) ? parentId : null;

const mostUrgent = (nodes: readonly RailNode[], members: readonly number[]): Kind => {
  const kinds: Kind[] = [];

  for (const at of members) {
    const status = statusOf(nodes[at]!);

    if (status) kinds.push(status.kind);
  }

  return byUrgency(kinds)[0] ?? "idle";
};

/** RLT1: a deferred node whose parent is not; the Later band lists it at its top level. */
export const laterHead = (tree: RailTopology, at: number): boolean => tree.deferred[at] === true && (tree.parent[at] === -1 || tree.deferred[tree.parent[at]!] !== true);

/** Rows in tree order, with eligible Workstream children behind one reversible idle branch. */
export const layoutRail = (source: RailSource, view: RailView, section?: RailSection | "later"): RailRow[] => {
  const tree = indexed(source);

  const rows: RailRow[] = [];

  const pools: { shown: number[]; internal: number[]; folded: number[] }[] = [];

  const split = (parent: number, parentId: string | null, depth: number) => {
    const canFold = parent !== -1 && isWorkstream(tree.nodes[parent]!);
    const pool = pools[depth] ??= { shown: [], internal: [], folded: [] };
    const { shown, internal, folded } = pool;

    shown.length = internal.length = folded.length = 0;

    for (let child = tree.starts[parent + 1]!; child < tree.starts[parent + 2]!; child += 1) {
      const at = tree.children[child]!;

      if (parent === -1 && section !== undefined && (tree.deferred[at] ? "later" : tree.section[at]) !== section) continue;

      if (parent !== -1 && section !== undefined && laterHead(tree, at)) continue;
      const node = tree.nodes[at]!;
      const foldId = canFold ? foldIdOf(node, parentId, view) : null;
      const lifted = node.id === view.selected && !view.unfolded.has(foldId);

      (foldId === null || lifted ? shown : node.visibility === "internal" ? internal : folded).push(at);
    }

    return pool;
  };

  const foldGroup = (group: "idle" | "internal", members: number[], id: string, parentId: string, depth: number, trail: number, continues: boolean) => {
    if (members.length === 0) return;
    const open = view.unfolded.has(id);
    const own = trailWith(trail, depth - 1, continues);

    rows.push({ kind: "fold", key: `fold:${id}`, depth, parent: parentId, group, status: group === "idle" ? "idle" : mostUrgent(tree.nodes, members), count: members.length, open, trail: own });

    if (open) for (let child = 0; child < members.length; child += 1)
      rowOfNode(members[child]!, depth + 1, trailWith(own, depth, child < members.length - 1));
  };

  const foldRows = (parentId: string, depth: number, trail: number, internal: number[], folded: number[]) => {
    foldGroup("internal", internal, `internal:${parentId}`, parentId, depth, trail, folded.length > 0);
    foldGroup("idle", folded, parentId, parentId, depth, trail, false);
  };

  /** The trail records which ancestor connectors continue below this row. Its output
   * may be quadratic on a chain; ancestry searches and sibling sorting are not repeated. */
  const rowsOf = (parent: number, depth: number, trail: number): void => {
    if (tree.starts[parent + 1] === tree.starts[parent + 2]) return;
    const parentId = tree.nodes[parent]?.id ?? null;
    const { shown, internal, folded } = split(parent, parentId, depth);
    const more = internal.length > 0 || folded.length > 0;

    for (let position = 0; position < shown.length; position += 1)
      rowOfNode(shown[position]!, depth, depth === 0 ? 0 : trailWith(trail, depth - 1, position < shown.length - 1 || more));

    if (parentId !== null) foldRows(parentId, depth, trail, internal, folded);
  };

  /** U5940a: a collapsed row counts only the children in progress, as its expanded Workstream shows them. */
  const settledChild = (node: RailNode): boolean => {
    const parent = node.parent === null ? undefined : tree.nodes[tree.index.get(node.parent) ?? -1];

    return parent !== undefined && isWorkstream(parent) && node.visibility !== "internal" && isFoldedAgent(node, view);
  };

  const rowOfNode = (at: number, depth: number, trail: number): void => {
    const node = tree.nodes[at]!;
    const collapsed = isFoldable(node) && view.collapsed.has(node.id);

    const row: RailRow = {
      kind: "node", key: `node:${node.id}`, depth, node, trail,
      children: false,
      collapsed: collapsed ? { agents: agentKindsBelow(tree, node.id, undefined, settledChild) } : null,
    };

    rows.push(row);

    if (collapsed) return;
    const below = rows.length;

    rowsOf(at, depth + 1, trail);
    row.children = rows.length > below;
  };

  rowsOf(-1, 0, 0);

  if (section === "later") for (const at of tree.children) if (tree.parent[at] !== -1 && laterHead(tree, at)) rowOfNode(at, 0, 0);

  return rows;
};
