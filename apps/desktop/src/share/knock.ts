import type { RailNode } from "@contracts/agent/RailNode";

const KNOCK_LABEL = /^@([^\s@]+) knocks$/;

/** SH22: the login of the person whose waiting Knock makes this Workstream's Door `needs-you`, or `null` when the Door's status is anything else. */
export const knockerOf = (node: RailNode): string | null => {
  if (node.kind !== "workstream" || node.status?.kind !== "needs-you") return null;

  return KNOCK_LABEL.exec(node.status.label)?.[1] ?? null;
};
