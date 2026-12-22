import type { RailNode } from "@contracts/agent/RailNode";
import type { Comment } from "@contracts/todo/Comment";
import type { UnreadComment } from "@contracts/todo/UnreadComment";
import type { DoorNode } from "../state/doorNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { attentionOrder, queueEntries, raisesAttention, type Dismissed } from "../rail/attention";

export type CommentThread = { todo: number; title: string; latest: Comment; count: number };

const threadsOf = (comments: readonly UnreadComment[]): CommentThread[] => [...comments.reduce((threads, row) => threads.set(row.todo, {
  todo: row.todo, title: row.title, latest: row.comment, count: (threads.get(row.todo)?.count ?? 0) + 1,
}), new Map<number, CommentThread>()).values()];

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

