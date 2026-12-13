import { applied } from "./pending";
import type { AppSeam } from "./seam";
import type { RailMoved } from "@contracts/agent/RailMoved";

export const moveAcross = async (from: AppSeam, to: AppSeam, id: string): Promise<RailMoved> => {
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

  await applied(() => from.rpc("rail.remove", { id, operation: "moved" }));

  return moved;
};
