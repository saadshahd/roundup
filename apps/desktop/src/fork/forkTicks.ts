import type { RailNode } from "@contracts/agent/RailNode";
import { createEffect, createMemo, createSignal, untrack } from "solid-js";
import type { ForkPick } from "../app/seam";

export type ForkRow = { id: string; name: string; kind: "project" | "door" | "agent"; path: string; children: ForkRow[] };

export type ForkSource = { path: string; name: string; nodes: readonly RailNode[] };

const rowOf = (path: string, nodes: readonly RailNode[], parent: string | null): ForkRow[] =>
  nodes
    .filter(node => node.parent === parent && node.kind !== "group")
    .sort((a, b) => a.order - b.order)
    .map(node => ({ id: `${path}\n${node.id}`, name: node.name, kind: node.kind === "workstream" ? "door" : "agent", path, children: rowOf(path, nodes, node.id) }));

export const forkRows = (sources: readonly ForkSource[]): ForkRow[] => sources.map(source => {
  const flat = source.nodes.map(node => ({ ...node, parent: groupParent(source.nodes, node) }));

  return { id: source.path, name: source.name, kind: "project", path: source.path, children: rowOf(source.path, flat, null) };
});

const groupParent = (nodes: readonly RailNode[], node: RailNode): string | null => {
  let parent = node.parent;

  while (parent !== null) {
    const above = nodes.find(each => each.id === parent);

    if (above?.kind !== "group") return parent;
    parent = above.parent;
  }

  return null;
};

const below = (row: ForkRow): ForkRow[] => row.children.flatMap(child => [child, ...below(child)]);

export const createForkTicks = (rows: () => ForkRow[]) => {
  const all = () => rows().flatMap(row => [row, ...below(row)]);
  const [kept, setKept] = createSignal<ReadonlySet<string>>(new Set(untrack(() => all().map(row => row.id))), { ownedWrite: true });
  const parents = createMemo(() => new Map(rows().flatMap(root => [root, ...below(root)].flatMap(row => row.children.map(child => [child.id, row] as const)))));
  const byId = createMemo(() => new Map(all().map(row => [row.id, row] as const)));

  createEffect(byId, ids => {
    setKept(each => [...each].every(id => ids.has(id)) ? each : new Set([...each].filter(id => ids.has(id))));
  });

  const state = (id: string): boolean | "indeterminate" => {
    const row = byId().get(id);

    if (!row || !kept().has(id)) return false;

    return below(row).every(child => kept().has(child.id)) ? true : "indeterminate";
  };

  const toggle = (id: string) => {
    const row = byId().get(id);

    if (!row) return;
    const next = new Set(kept());
    const subtree = [row, ...below(row)];

    if (state(id) === true) subtree.forEach(each => next.delete(each.id));
    else {
      subtree.forEach(each => next.add(each.id));

      for (let up = parents().get(id); up; up = parents().get(up.id)) next.add(up.id);
    }

    setKept(next);
  };

  const picks = (): ForkPick[] => rows().filter(row => kept().has(row.id)).map(row => {
    const agents = below(row);
    const ticked = agents.filter(agent => kept().has(agent.id));

    return { key: row.path, agents: ticked.length === agents.length ? "all" : ticked.length === 0 ? "none" : ticked.map(agent => agent.id.slice(row.path.length + 1)) };
  });

  return { state, toggle, picks };
};
