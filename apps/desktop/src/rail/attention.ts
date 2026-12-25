import type { RailNode } from "@contracts/agent/RailNode";
import type { Status } from "@contracts/Status";
import { descendantsOf, type RailSource } from "../state/railTopology";
import { isDoor, type DoorNode } from "../state/doorNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";

export type Dismissed = (item: RailNode | TerminalInfo) => boolean;

const none: Dismissed = () => false;

export const statusOf = (node: RailNode): Status | null => isDoor(node) ? node.status : null;

export type Holder = { status?: Status | null; alert_level?: RailNode["alert_level"] };

export const raisesAttention = (node: RailNode): node is DoorNode => isDoor(node) && node.later !== true && node.settled !== true && node.alert_level !== "quiet" && !(node.kind === "workstream" && node.attempt === null);

export type AttentionEntry = { kind: "agent"; node: DoorNode; status: Status } | { kind: "terminal"; terminal: TerminalInfo; status: Status };

const isUrgent = (status: Status | null | undefined): status is Status => status?.kind === "error" || status?.kind === "needs-you";

export const attentionList = (nodes: readonly RailNode[], terminals: readonly TerminalInfo[], dismissed: Dismissed = none): AttentionEntry[] => {
  const panes = new Set(nodes.flatMap((node) => !isDoor(node) || node.terminal_id === null ? [] : [node.terminal_id]));

  return [
    ...nodes.flatMap((node): AttentionEntry[] => raisesAttention(node) && isUrgent(node.status) && !dismissed(node) ? [{ kind: "agent", node, status: node.status }] : []),
    ...terminals.flatMap((terminal): AttentionEntry[] => !panes.has(terminal.id) && isUrgent(terminal.status) && !dismissed(terminal) ? [{ kind: "terminal", terminal, status: terminal.status }] : []),
  ];
};

const isDeep = (status: Status) => status.waiting?.weight !== "quick";

export const byAttention = (a: { status: Status }, b: { status: Status }) =>
  Number(a.status.kind !== "error") - Number(b.status.kind !== "error")
  || (a.status.kind === "needs-you" && b.status.kind === "needs-you" ? Number(isDeep(a.status)) - Number(isDeep(b.status)) : 0)
  || a.status.since - b.status.since;

export type QueueSource = { path: string; name: string; nodes: readonly RailNode[]; terminals?: readonly TerminalInfo[] | undefined; dismissed?: Dismissed | undefined };

export type QueueItem = { kind: "agent"; path: string; project: string; node: DoorNode; status: Status; weight: "quick" | "deep" };

export type AttentionQueueItem =
  | QueueItem
  | { kind: "terminal"; path: string; project: string; terminal: TerminalInfo; status: Status; weight: "quick" | "deep" };

export const queueEntries = (sources: readonly QueueSource[]): AttentionQueueItem[] =>
  sources
    .flatMap(({ path, name, nodes, terminals = [], dismissed = none }) =>
      attentionList(nodes, terminals, dismissed).map((entry): AttentionQueueItem =>
        entry.kind === "agent"
          ? { kind: "agent", path, project: name, node: entry.node, status: entry.status, weight: isDeep(entry.status) ? "deep" : "quick" }
          : { kind: "terminal", path, project: name, terminal: entry.terminal, status: entry.status, weight: isDeep(entry.status) ? "deep" : "quick" },
      ),
    )
    .sort(byAttention);

export const attentionOrder = (nodes: readonly RailNode[], terminals: readonly TerminalInfo[], dismissed: Dismissed = none): AttentionEntry[] =>
  queueEntries([{ path: "", name: "", nodes, terminals, dismissed }]);

export const queueOrder = (sources: readonly QueueSource[]): QueueItem[] =>
  queueEntries(sources).filter((entry): entry is QueueItem => entry.kind === "agent");

export const nextInQueue = (queue: readonly QueueItem[], selected: { path: string | null; id: string | null }): QueueItem | null => {
  const at = queue.findIndex((item) => item.path === selected.path && item.node.id === selected.id);

  return queue[(at + 1) % queue.length] ?? null;
};

export const holdersOf = (nodes: readonly RailNode[], entries: readonly (AttentionEntry | AttentionQueueItem)[], dismissed: Dismissed = none): Holder[] => [
  ...nodes.filter((node) => raisesAttention(node) && !dismissed(node)),
  ...entries.flatMap((entry) => entry.kind === "terminal" ? [entry.terminal] : []),
];

export const attentionHolders = (nodes: readonly RailNode[], terminals: readonly TerminalInfo[], dismissed: Dismissed = none): Holder[] =>
  holdersOf(nodes, attentionList(nodes, terminals, dismissed), dismissed);

export const attentionCounts = (holders: readonly Holder[]) => {
  const kinds = holders.map((holder) => holder.status?.kind);

  return { needsYou: kinds.filter((kind) => kind === "needs-you").length, error: kinds.filter((kind) => kind === "error").length };
};

export const markedBy = (source: RailSource, node: RailNode, folded: boolean, dismissed: Dismissed): RailNode[] =>
  [node, ...(folded ? descendantsOf(source, node.id) : [])].filter(each => raisesAttention(each) && (each.status?.kind === "needs-you" || each.status?.kind === "error") && !dismissed(each));

export const markDoneOf = (rail: { topology(): RailSource; collapsed(): ReadonlySet<string>; dismissed: Dismissed; dismiss(item: RailNode): void }, node: RailNode) => {
  const marked = () => markedBy(rail.topology(), node, rail.collapsed().has(node.id), rail.dismissed);

  return { offered: () => marked().length > 0, run: () => { for (const each of marked()) rail.dismiss(each); } };
};
