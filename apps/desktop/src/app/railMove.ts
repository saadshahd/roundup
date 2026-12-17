import { applied } from "./pending";
import { RpcError, type AppSeam } from "./seam";
import type { RailMoved } from "@contracts/agent/RailMoved";
import { copy } from "./copy";

export const moveAcross = async (from: AppSeam, to: AppSeam, id: string, names: { item: string; from: string; to: string }): Promise<RailMoved> => {
  const bundle = await from.rpc("rail.moveToProject", { id });
  const sessions = new Set<string>();

  const nodes = bundle.nodes.map(moved => {
    const session = moved.conversation?.session;

    if (session === undefined || !sessions.has(session)) {
      if (session !== undefined) sessions.add(session);

      return moved;
    }

    return { ...moved, conversation: null };
  });

  const moved = await to.rpc("rail.moveFromProject", { ...bundle, nodes });

  const undo = async (error: Error): Promise<never> => {
    const root = moved.ids.find(pair => pair.from === id)?.to;
    const whole = bundle.nodes.some(entry => entry.node.id === id && entry.node.kind === "workstream");

    try {
      if (root === undefined) throw error;

      await applied(() => to.rpc("rail.remove", whole ? { id: root, scope: "all" } : { id: root }));
    } catch {
      throw new RpcError(-32602, copy.movedTwice(names.item, names.from, names.to));
    }

    throw error;
  };

  let removal;

  try {
    removal = await applied(() => from.rpc("rail.remove", { id, operation: `moved-${crypto.randomUUID()}` }));
  } catch (error) {
    return undo(error instanceof Error ? error : new Error(String(error)));
  }

  const running = removal?.kept.find(item => item.reason === "running");

  if (running) return undo(new RpcError(-32602, copy.stopFirst(running.name)));

  return moved;
};
