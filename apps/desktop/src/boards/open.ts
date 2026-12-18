import { createSignal } from "solid-js";
import type { Accessor } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";

export type BoardOpen = {
  projectPath: string;
  home: string;
  workstream: string | null;
  railItem: string | null;
};

const [current, setCurrent] = createSignal<BoardOpen | null>(null);

export const boardOpen: Accessor<BoardOpen | null> = current;

export const pullBoard = (entry: BoardOpen): void => {
  setCurrent(asked => asked !== null && asked.projectPath === entry.projectPath && asked.home === entry.home ? null : entry);
};

export const pullWorkstream = (entry: BoardPlace & { projectPath: string; railItem: string | null }): void => {
  if (entry.home !== null) pullBoard({ projectPath: entry.projectPath, home: entry.home, workstream: entry.workstream, railItem: entry.railItem });
};

/** The local storage key that remembers a Board's own Agent on this Mac (SB13). */
export const boardAgentKey = (projectPath: string, home: string): string => `roundup.boardAgent:${projectPath}:${home}`;

export const closeBoard = (): void => {
  setCurrent(null);
};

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
