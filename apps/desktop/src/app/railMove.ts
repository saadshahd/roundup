import type { AppSeam } from "./seam";
import type { RailMoved } from "@contracts/agent/RailMoved";

/** RM9814: the two Daemons never speak, so the App carries the bundle; the source's rows go only once the target holds them, and a failure at any step leaves the source untouched. */
export const moveAcross = async (from: AppSeam, to: AppSeam, id: string): Promise<RailMoved> => {
  const bundle = await from.rpc("rail.moveToProject", { id });
  const sessions = new Set<string>();

  // One conversation is carried once, whichever rows share it.
  const nodes = bundle.nodes.map(moved => {
    const session = moved.conversation?.session;

    if (session === undefined || !sessions.has(session)) {
      if (session !== undefined) sessions.add(session);

      return moved;
    }

    return { ...moved, conversation: null };
  });

  const moved = await to.rpc("rail.moveFromProject", { ...bundle, nodes });

  await from.rpc("rail.remove", { id, operation: "moved" });

  return moved;
};
