import type { RailNode } from "@contracts/agent/RailNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import type { Status } from "@contracts/Status";
import { attentionOrder, type Dismissed } from "../rail/attention";
import { elapsed } from "../state/clock";

export type QueueProject = { path: string; name: string; nodes: readonly RailNode[]; terminals?: readonly TerminalInfo[]; dismissed?: Dismissed };

export const askProjects = (
  entries: readonly (readonly [string, { rail: { nodes: readonly RailNode[]; terminals: () => readonly TerminalInfo[]; dismissed: Dismissed } }])[],
  tabs: readonly { project: { path: string; name: string } }[],
): QueueProject[] => entries.map(([path, connection]) => ({ path, name: tabs.find(tab => tab.project.path === path)?.project.name ?? path, nodes: connection.rail.nodes, terminals: connection.rail.terminals(), dismissed: connection.rail.dismissed }));

export type QueueEntry = { key: string; ask: string; agent: string; project: string; path: string; status: Status; id: string | null };

export const queueOf = (projects: readonly QueueProject[]): QueueEntry[] => projects
  .flatMap(project => attentionOrder(project.nodes, project.terminals ?? [], project.dismissed).map((entry): QueueEntry => entry.kind === "agent"
    ? { key: `${project.path}:${entry.node.id}`, ask: entry.status.label, agent: entry.node.name, project: project.name, path: project.path, status: entry.status, id: entry.node.id }
    : { key: `${project.path}:terminal:${entry.terminal.id}`, ask: entry.status.label, agent: entry.terminal.title ?? entry.terminal.id, project: project.name, path: project.path, status: entry.status, id: null }))
  .sort((a, b) => Number(a.status.kind !== "error") - Number(b.status.kind !== "error") || a.status.since - b.status.since);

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
