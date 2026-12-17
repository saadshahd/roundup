import type { RailNode } from "@contracts/agent/RailNode";
import type { Comment } from "@contracts/todo/Comment";
import type { UnreadComment } from "@contracts/todo/UnreadComment";
import type { DoorNode } from "../state/doorNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { attentionOrder, isSnoozed, queueEntries, raisesAttention, type Dismissed } from "../rail/attention";

/** U3742: one Todo's unread comments as one entry; `latest` gives its author and line. */
export type CommentThread = { todo: number; title: string; latest: Comment; count: number };

/** One thread per Todo, in the order of each Todo's oldest unread comment. */
const threadsOf = (comments: readonly UnreadComment[]): CommentThread[] => [...comments.reduce((threads, row) => threads.set(row.todo, {
  todo: row.todo, title: row.title, latest: row.comment, count: (threads.get(row.todo)?.count ?? 0) + 1,
}), new Map<number, CommentThread>()).values()];

/** Attention order establishes the groups; comment-only Agents follow in unread order, each thread under its latest author. */
export const sectionsOf = (nodes: readonly RailNode[], comments: readonly UnreadComment[], dismissed?: Dismissed, terminals: readonly TerminalInfo[] = []) => {
  const attention = queueEntries([{ path: "", name: "", nodes, terminals, dismissed }]).map(entry => entry.kind === "agent"
    ? { id: entry.node.id, node: entry.node, terminal: undefined }
    : { id: `terminal:${entry.terminal.id}`, node: undefined, terminal: entry.terminal });

  const threads = threadsOf(comments);

  const ids = [...new Set([...attention.map(entry => entry.id), ...threads.map(thread => thread.latest.author.id)])];

  return ids.map(id => {
    const entry = attention.find(each => each.id === id);

    return { id, node: entry?.node, terminal: entry?.terminal, threads: threads.filter(thread => thread.latest.author.id === id) };
  });
};

export const snoozedOf = (nodes: readonly RailNode[], dismissed?: Dismissed): DoorNode[] => nodes
  .filter((node): node is DoorNode => raisesAttention(node) && isSnoozed(node) && !dismissed?.(node))
  .sort((a, b) => (a.kind === "agent" ? a.snoozed_until ?? 0 : 0) - (b.kind === "agent" ? b.snoozed_until ?? 0 : 0));
