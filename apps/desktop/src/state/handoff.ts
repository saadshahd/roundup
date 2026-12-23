import type { RailNode } from "@contracts/agent/RailNode";

type Row = Pick<RailNode, "id" | "kind" | "parent">;

export const handoffTaker = (before: readonly Row[], after: readonly Row[], gone: string, seen: ReadonlySet<string>): string | null => {
  const old = before.find(row => row.id === gone);

  if (!old || old.kind !== "agent") return null;

  const was = before.flatMap(row => row.parent === old.parent ? [row.id] : []);
  const now = after.flatMap(row => row.parent === old.parent && row.kind === "agent" ? [row.id] : []);
  const at = was.indexOf(gone);
  const ahead = was[at - 1];

  if (ahead !== undefined && !seen.has(ahead) && now.includes(ahead)) return ahead;

  const standing = after.filter(row => row.parent === old.parent)[at];

  return standing !== undefined && standing.kind === "agent" && !seen.has(standing.id) ? standing.id : null;
};
