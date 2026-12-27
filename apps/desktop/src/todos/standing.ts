import type { RailNode } from "@contracts/agent/RailNode";
import type { Handed } from "@contracts/todo/Handed";
import type { Kind } from "@contracts/Kind";
import type { TodoRow } from "@contracts/todo/TodoRow";
import { copy } from "./copy";
import { nowTodos } from "./todoView";

export type Standing = { kind: Kind; line: string | null };

type AgentNode = Extract<RailNode, { kind: "agent" }>;

const URGENCY: readonly Kind[] = ["needs-you", "error"];

const urgencyOf = (kind: Kind) => URGENCY.includes(kind) ? URGENCY.indexOf(kind) : URGENCY.length;

const isUsers = (todo: TodoRow) => todo.owner?.kind === "user" || (todo.owner === null && todo.handling === "user");

const currentTodos = (open: readonly TodoRow[], handed: readonly Handed[], agents: ReadonlyMap<string, AgentNode>) => {
  const current = new Map<string, TodoRow>();
  const latest = nowTodos(open, handed, new Set(agents.keys()));
  const ready = open.filter(todo => todo.owner?.kind === "agent" && !todo.blocked);

  for (const todo of [...ready.filter(todo => latest.has(todo.id)), ...ready]) if (todo.owner && !current.has(todo.owner.id)) current.set(todo.owner.id, todo);

  return current;
};

const agentStanding = (agent: AgentNode, alone: boolean): Standing | null => {
  switch (agent.status?.kind) {
    case "needs-you": return { kind: "needs-you", line: copy.agentNeedsYou(agent.name) };
    case "error": return { kind: "error", line: copy.agentFailed(agent.name) };
    case "blocked": return { kind: "blocked", line: copy.agentWaits(agent.name) };
    case "working": return { kind: "working", line: alone ? null : agent.name };
    case "idle":
    case "done":
    case undefined: return null;
  }
};

export const standingsOf = (input: { open: readonly TodoRow[]; nodes: readonly RailNode[]; handed: readonly Handed[]; scope: string | null }): ReadonlyMap<number, Standing> => {
  const agents = new Map(input.nodes.flatMap(node => node.kind === "agent" ? [[node.id, node] as const] : []));

  const yours = input.open.filter(isUsers).map(todo => {
    const maker = todo.creator.kind === "agent" ? agents.get(todo.creator.id)?.name : undefined;

    return [todo.id, { kind: "needs-you", line: maker === undefined ? copy.yours : copy.yoursFrom(maker) }] as const;
  });

  const theirs = [...currentTodos(input.open, input.handed, agents)].flatMap(([id, todo]) => {
    const agent = agents.get(id);
    const standing = agent && agentStanding(agent, id === input.scope);

    return standing ? [[todo.id, standing] as const] : [];
  });

  return new Map<number, Standing>([...yours, ...theirs].toSorted((a, b) => urgencyOf(a[1].kind) - urgencyOf(b[1].kind)));
};
