import type { RailNode } from "@contracts/agent/RailNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import type { Status } from "@contracts/Status";
import { attentionList, byAttention, type Dismissed } from "../rail/attention";
import { elapsed } from "../state/clock";

export type QueueProject = { path: string; name: string; nodes: readonly RailNode[]; terminals?: readonly TerminalInfo[]; dismissed?: Dismissed };

export const askProjects = (
  entries: readonly (readonly [string, { rail: { nodes: readonly RailNode[]; terminals: () => readonly TerminalInfo[]; dismissed: Dismissed } }])[],
  tabs: readonly { project: { path: string; name: string } }[],
): QueueProject[] => entries.map(([path, connection]) => ({ path, name: tabs.find(tab => tab.project.path === path)?.project.name ?? path, nodes: connection.rail.nodes, terminals: connection.rail.terminals(), dismissed: connection.rail.dismissed }));

export type QueueEntry = { key: string; ask: string; agent: string; project: string; path: string; status: Status; id: string | null };

export const queueOf = (projects: readonly QueueProject[]): QueueEntry[] => projects
  .flatMap(project => attentionList(project.nodes, project.terminals ?? [], project.dismissed).map((entry): QueueEntry => {
    const [id, agent, ref] = entry.kind === "agent" ? [entry.node.id, entry.node.name, entry.node.id] : [null, entry.terminal.title ?? entry.terminal.id, `terminal:${entry.terminal.id}`];

    return { key: `${project.path}:${ref}`, ask: entry.status.label, agent, project: project.name, path: project.path, status: entry.status, id };
  }))
  .sort(byAttention);

export const waited = (since: number, now: number): string => {
  const age = elapsed(since, now);

  switch (age.unit) {
    case "now": return "now";
    case "date": return age.date;
    case "minutes": return `${age.value}m`;
    case "hours": return `${age.value}h`;
    case "days": return `${age.value}d`;
    case "weeks": return `${age.value}w`;
  }
};
