import type { RailNode } from "@contracts/agent/RailNode";
import type { DoorNode } from "../state/doorNode";

export type Slot = { id: string; roll?: string[]; workstream?: string; name?: string | undefined };

type Group = { id: string; node: DoorNode | undefined };

const workstreamOf = (nodes: readonly RailNode[], id: string): string | null => {
  const parentOf = (node: RailNode) => nodes.find(each => each.id === node.parent);

  for (let node = nodes.find(each => each.id === id); node; node = parentOf(node)) if (node.kind === "workstream") return node.id;

  return null;
};

export const rollUp = (groups: readonly Group[], nodes: readonly RailNode[]): Slot[] => {
  const asked = new Map(groups.map(group => [group.id, group.node?.status?.kind === "needs-you" ? workstreamOf(nodes, group.id) : null]));
  const members = new Map<string, string[]>();

  for (const [id, workstream] of asked) if (workstream) members.set(workstream, [...members.get(workstream) ?? [], id]);

  const rolled = new Set<string>();

  return groups.flatMap((group): Slot[] => {
    const workstream = asked.get(group.id) ?? null;
    const ids = workstream ? members.get(workstream) ?? [] : [];

    if (!workstream || ids.length < 2) return [{ id: group.id }];

    if (rolled.has(workstream)) return [];

    rolled.add(workstream);

    return [{ id: group.id, roll: ids, workstream, name: nodes.find(each => each.id === workstream)?.name }];
  });
};
