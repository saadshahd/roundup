import type { RailNode } from "@contracts/agent/RailNode";

const KNOCK_LABEL = /^@([^\s@]+) knocks$/;

export const knockerOf = (node: RailNode): string | null => {
  if (node.kind !== "workstream" || node.status?.kind !== "needs-you") return null;

  return KNOCK_LABEL.exec(node.status.label)?.[1] ?? null;
};
