import type { RailNode } from "@contracts/agent/RailNode";
import type { Status } from "@contracts/Status";
import { descendantsOf, type RailSource } from "../state/railTopology";
import { isDoor, type DoorNode } from "../state/doorNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";

/** U5151c, U7189: whether the owner dismissed the node's current failure, or has seen the Terminal's current status. */
export type Dismissed = (item: RailNode | TerminalInfo) => boolean;

const none: Dismissed = () => false;

export const statusOf = (node: RailNode): Status | null => isDoor(node) ? node.status : null;

/** What counts toward attention: a node or Terminal, whose Status may be absent (a Group has none). */
export type Holder = { status?: Status | null; alert_level?: RailNode["alert_level"] };

/** U5502, U7189: whether a node may raise attention at all: a Door that is not Quiet and, for a Workstream, has had an Attempt. */
export const raisesAttention = (node: RailNode): node is DoorNode => isDoor(node) && node.later !== true && node.alert_level !== "quiet" && !(node.kind === "workstream" && node.attempt === null);

/** U7189: one thing that needs the user: an Agent or Door, or a Terminal no node holds as its pane, whose program reported `needs-you` or `error`. */
export type AttentionEntry = { kind: "agent"; node: DoorNode; status: Status } | { kind: "terminal"; terminal: TerminalInfo; status: Status };

export const isSnoozed = (node: RailNode, now: number = Date.now()): boolean =>
  node.kind === "agent" && node.status?.kind === "needs-you" && node.snoozed_until !== undefined && node.snoozed_until > now;

/** Whether a Status needs the user: Kind `needs-you` or `error`. */
const isUrgent = (status: Status | null | undefined): status is Status => status?.kind === "error" || status?.kind === "needs-you";

/**
 * U7189: the one list the Dock badge, the menu bar's Waiting rows, the Project tab's counts, the Rail's counts, Needs you and Jump read: the nodes that may raise attention whose Kind is `needs-you` or an `error` not dismissed,
 * then the Terminals that need you (PS11.1; an Agent's own screen counts through the Agent) until the owner has seen them.
 */
export const attentionList = (nodes: readonly RailNode[], terminals: readonly TerminalInfo[], dismissed: Dismissed = none): AttentionEntry[] => {
  const panes = new Set(nodes.flatMap((node) => !isDoor(node) || node.terminal_id === null ? [] : [node.terminal_id]));

  return [
    ...nodes.flatMap((node): AttentionEntry[] => raisesAttention(node) && isUrgent(node.status) && !dismissed(node) && !isSnoozed(node) ? [{ kind: "agent", node, status: node.status }] : []),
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

/** U7189: the entries of `attentionList`, most urgent first: Kind `error` before `needs-you`, Quick before Deep within `needs-you`, then the oldest Status. */
export const attentionOrder = (nodes: readonly RailNode[], terminals: readonly TerminalInfo[], dismissed: Dismissed = none): AttentionEntry[] =>
  queueEntries([{ path: "", name: "", nodes, terminals, dismissed }]);

export const queueOrder = (sources: readonly QueueSource[]): QueueItem[] =>
  queueEntries(sources).filter((entry): entry is QueueItem => entry.kind === "agent");

export const nextInQueue = (queue: readonly QueueItem[], selected: { path: string | null; id: string | null }): QueueItem | null => {
  const at = queue.findIndex((item) => item.path === selected.path && item.node.id === selected.id);

  return queue[(at + 1) % queue.length] ?? null;
};

/** PS12, U7189: what counts toward attention in one Project: the nodes that may raise attention and their Terminals that need you, so the count, the Dock badge and Needs you agree. */
export const attentionHolders = (nodes: readonly RailNode[], terminals: readonly TerminalInfo[], dismissed: Dismissed = none): Holder[] => [
  ...nodes.filter((node) => raisesAttention(node) && !dismissed(node) && !isSnoozed(node)),
  ...attentionList(nodes, terminals, dismissed).flatMap((entry) => entry.kind === "terminal" ? [entry.terminal] : []),
];

/** How many holders of each attention Kind (U182's tooltip reads both). */
export const attentionCounts = (holders: readonly Holder[]) => {
  const kinds = holders.map((holder) => holder.status?.kind);

  return { needsYou: kinds.filter((kind) => kind === "needs-you").length, error: kinds.filter((kind) => kind === "error").length };
};

/** U7915b, U7915c: the nodes a Mark done on the row clears: its own `needs-you` not yet marked, and, while the row is folded, those of the Agents below it. */
export const markedBy = (source: RailSource, node: RailNode, folded: boolean, dismissed: Dismissed): RailNode[] =>
  [node, ...(folded ? descendantsOf(source, node.id) : [])].filter(each => raisesAttention(each) && each.status?.kind === "needs-you" && !dismissed(each));

export const markDoneOf = (rail: { topology(): RailSource; collapsed(): ReadonlySet<string>; dismissed: Dismissed; dismiss(item: RailNode): void }, node: RailNode) => {
  const marked = () => markedBy(rail.topology(), node, rail.collapsed().has(node.id), rail.dismissed);

  return { offered: () => marked().length > 0, run: () => { for (const each of marked()) rail.dismiss(each); } };
};
