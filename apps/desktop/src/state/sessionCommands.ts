import { createMemo } from "solid-js";
import type { SessionCommand } from "@contracts/agent/SessionCommand";
import type { ConnectedProject } from "./connectedProject";
import { createReply } from "./read";

export type SlashRow = { value: string; label: string; description: string; hint: string; source: string };

const branchOf = (todo: number) => `hum/${todo}`;

const sourceOf = (command: SessionCommand, builtinSource: string) =>
  command.builtin ? builtinSource : command.name.includes(":") ? command.name.slice(0, command.name.indexOf(":")) : "";

export const sessionOf = (nodes: ConnectedProject["rail"]["nodes"], todo: number): string | null => {
  const on = nodes.flatMap(node => node.kind === "agent" && (node.worktree?.branch === branchOf(todo) || (node.place?.branch === branchOf(todo))) ? [node] : []);
  const latest = on.reduce<(typeof on)[number] | undefined>((best, node) => (best === undefined || BigInt(node.attempt ?? "0") >= BigInt(best.attempt ?? "0") ? node : best), undefined);

  return latest?.id ?? null;
};

export const todoSession = (connected: Pick<ConnectedProject, "rail">, todo: () => number | null) =>
  createMemo(() => {
    const id = todo();

    return id === null ? null : sessionOf(connected.rail.nodes, id);
  });

export const createSessionCommands = (connected: Pick<ConnectedProject, "app">, agent: () => string | null, builtinSource: string) => {
  const listed = createReply(() => agent() ?? false, id => connected.app.rpc("agent.commands", { id }));

  return createMemo((): readonly SlashRow[] => (listed.reply()?.commands ?? []).map(command => ({
    value: command.name, label: command.name, description: command.description, hint: command.argumentHint,
    source: sourceOf(command, builtinSource),
  })));
};
