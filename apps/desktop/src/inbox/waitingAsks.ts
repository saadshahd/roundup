import type { RailNode } from "@contracts/agent/RailNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import type { Status } from "@contracts/Status";
import { queueEntries, type AttentionQueueItem, type Dismissed } from "../rail/attention";

export type QueueProject = { path: string; name: string; nodes: readonly RailNode[]; terminals?: readonly TerminalInfo[]; dismissed?: Dismissed };

export type QueueEntry = { key: string; ask: string; agent: string; project: string; path: string; status: Status; weight: "quick" | "deep"; id: string | null; terminal?: TerminalInfo | undefined };

export const queueEntryOf = (entry: AttentionQueueItem): QueueEntry => {
  const [id, agent, ref, terminal] = entry.kind === "agent"
    ? [entry.node.id, entry.node.name, entry.node.id, undefined]
    : [null, entry.terminal.title ?? entry.terminal.id, `terminal:${entry.terminal.id}`, entry.terminal];

  return { key: `${entry.path}:${ref}`, ask: entry.status.label, agent, project: entry.project, path: entry.path, status: entry.status, weight: entry.weight, id, terminal };
};

export const queueOf = (projects: readonly QueueProject[]): QueueEntry[] => queueEntries(projects).map(queueEntryOf);
