import type { RailNode } from "@contracts/agent/RailNode";

const ancestorOf = (nodes: readonly RailNode[], id: string | null): RailNode | undefined => {
  let node = id === null ? undefined : nodes.find(each => each.id === id);

  while (node) {
    if (node.kind === "workstream") return node;

    const parent = node.parent;

    node = parent === null || parent === undefined ? undefined : nodes.find(each => each.id === parent);
  }

  return undefined;
};

export type BoardPlace = { home: string | null; workstream: string | null };

export const homeOf = (nodes: readonly RailNode[], selected: string | null): BoardPlace => {
  const node = ancestorOf(nodes, selected);

  if (node === undefined) return { home: null, workstream: null };

  return { home: node.id, workstream: node.name };
};

export const agentsOf = (nodes: readonly RailNode[], home: string): RailNode[] => nodes.filter(node => {
  if (node.kind !== "agent") return false;

  if (home === null) return node.parent === null;

  let parent: string | null = node.parent;

  while (parent !== null) {
    if (parent === home) return true;

    parent = nodes.find(each => each.id === parent)?.parent ?? null;
  }

  return false;
});
