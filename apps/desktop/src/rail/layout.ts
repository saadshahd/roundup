import type { Kind } from "@contracts/Kind";
import type { RailNode } from "@contracts/agent/RailNode";
import type { RailSection } from "../state/railStorage";
import { descendantsOf, indexed, isFoldable, isMode, isTodoGroup, isWorkstream, type RailSource, type RailTopology } from "../state/railTopology";
import { statusOf } from "./attention";
import { byUrgency } from "../ink/glyph";
import { trailWith } from "../ui/TreeView";

const IDLE_FOLD_MS = 60_000;

export type Collapsed = { agents: readonly Kind[] };

export type RailRow =
  | { kind: "node"; key: string; depth: number; node: RailNode; collapsed: Collapsed | null; trail: number; children: boolean }
  | { kind: "fold"; key: string; depth: number; parent: string; group: "idle" | "internal" | "settled" | "finished"; status: Kind; count: number; open: boolean; trail: number };

export type NodeRow = Extract<RailRow, { kind: "node" }>;

export type RailView = {
  collapsed: ReadonlySet<string>;
  unfolded: ReadonlySet<string | null>;
  now: number;
  selected?: string | null;
};

export { isMode };

export const agentKindsBelow = (source: RailSource, id: string, dismissed: (node: RailNode) => boolean = () => false, settled: (node: RailNode) => boolean = () => false): Kind[] =>
  byUrgency(descendantsOf(source, id).flatMap((node) => (node.kind === "agent" && node.alert_level !== "quiet" && node.status && !dismissed(node) && !settled(node) ? [node.status.kind] : [])));

const isFoldedAgent = (node: RailNode, view: RailView): boolean =>
  node.kind === "agent" &&
  (node.status?.kind === "done" || node.status?.kind === "idle" && view.now - node.status.since >= IDLE_FOLD_MS);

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

export const settledHead = (tree: RailTopology, at: number): boolean => tree.nodes[at]!.settled === true && tree.nodes[at]!.later !== true && (tree.parent[at] === -1 || tree.nodes[tree.parent[at]!]!.settled !== true);

export const laterHead = (tree: RailTopology, at: number): boolean => tree.deferred[at] === true && (tree.parent[at] === -1 || tree.deferred[tree.parent[at]!] !== true);

const finishedFoldId = (node: RailNode, parentId: string | null) => node.kind === "agent" && node.status?.kind === "done" ? parentId : null;

export const layoutRail = (source: RailSource, view: RailView, section?: RailSection | "later"): RailRow[] => {
  const tree = indexed(source);

  const rows: RailRow[] = [];

  const pools: { shown: number[]; internal: number[]; folded: number[]; settled: number[] }[] = [];

  const outOfSection = (parent: number, at: number): boolean => section !== undefined && (parent === -1 ? (tree.deferred[at] ? "later" : tree.section[at]) !== section : laterHead(tree, at));

  const split = (parent: number, parentId: string | null, depth: number) => {
    const foldIdFor = (node: RailNode) => {
      if (parent === -1) return null;

      if (isTodoGroup(tree.nodes[parent]!)) return finishedFoldId(node, parentId);

      return isWorkstream(tree.nodes[parent]!) ? foldIdOf(node, parentId, view) : null;
    };

    const pool = pools[depth] ??= { shown: [], internal: [], folded: [], settled: [] };
    const { shown, internal, folded, settled } = pool;

    shown.length = internal.length = folded.length = settled.length = 0;

    for (let child = tree.starts[parent + 1]!; child < tree.starts[parent + 2]!; child += 1) {
      const at = tree.children[child]!;

      if (outOfSection(parent, at)) continue;
      const node = tree.nodes[at]!;

      if (settledHead(tree, at)) {
        settled.push(at);
        continue;
      }

      const foldId = foldIdFor(node);
      const lifted = node.id === view.selected && !view.unfolded.has(foldId);

      (foldId === null || lifted ? shown : node.visibility === "internal" ? internal : folded).push(at);
    }

    return pool;
  };

  const foldGroup = (group: "idle" | "internal" | "settled" | "finished", members: number[], id: string, parentId: string, depth: number, trail: number, continues: boolean) => {
    if (members.length === 0) return;
    const open = view.unfolded.has(id);
    const own = depth === 0 ? 0 : trailWith(trail, depth - 1, continues);

    rows.push({ kind: "fold", key: `fold:${id}`, depth, parent: parentId, group, status: group === "idle" ? "idle" : group === "internal" ? mostUrgent(tree.nodes, members) : "done", count: members.length, open, trail: own });

    if (open) for (let child = 0; child < members.length; child += 1)
      rowOfNode(members[child]!, depth + 1, trailWith(own, depth, child < members.length - 1));
  };

  const foldRows = (parentId: string, depth: number, trail: number, internal: number[], folded: number[], settled: number[], todo: boolean) => {
    foldGroup("internal", internal, `internal:${parentId}`, parentId, depth, trail, folded.length + settled.length > 0);
    foldGroup(todo ? "finished" : "idle", folded, parentId, parentId, depth, trail, settled.length > 0);
    foldGroup("settled", settled, `settled:${parentId}`, parentId, depth, trail, false);
  };

  const rowsOf = (parent: number, depth: number, trail: number): void => {
    if (tree.starts[parent + 1] === tree.starts[parent + 2]) return;
    const parentId = tree.nodes[parent]?.id ?? null;
    const { shown, internal, folded, settled } = split(parent, parentId, depth);
    const more = internal.length + folded.length + settled.length > 0;

    for (let position = 0; position < shown.length; position += 1)
      rowOfNode(shown[position]!, depth, depth === 0 ? 0 : trailWith(trail, depth - 1, position < shown.length - 1 || more));

    if (parentId !== null) foldRows(parentId, depth, trail, internal, folded, settled, isTodoGroup(tree.nodes[parent]!));
    else foldGroup("settled", settled, `settled:${section ?? "rail"}`, "", depth, trail, false);
  };

  const settledChild = (node: RailNode): boolean => {
    const parent = node.parent === null ? undefined : tree.nodes[tree.index.get(node.parent) ?? -1];

    return parent !== undefined && isWorkstream(parent) && (node.settled === true || node.visibility !== "internal" && isFoldedAgent(node, view));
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
