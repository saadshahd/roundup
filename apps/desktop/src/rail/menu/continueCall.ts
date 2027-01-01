import type { RailNode } from "@contracts/agent/RailNode";
import type { AppSeam } from "../../app/seam";
import type { RailState } from "../../state/rail";
import { refuseFailedPickUps } from "../dayResult";
import { isMode } from "../layout";
import type { createModeRestart } from "./modeRestart";

export const continueCall = (app: Pick<AppSeam, "rpc">, rail: Pick<RailState, "startDoor" | "nodes">, restartMode: ReturnType<typeof createModeRestart>["restartMode"], node: RailNode, engine: string) => async () => {
  if (isMode(node)) await restartMode(node.id, undefined, engine);
  else if (node.kind === "workstream") await rail.startDoor(node.id, true, engine);
  else refuseFailedPickUps(await app.rpc("agent.pickUp", { id: node.id, scope: null, engine }), rail.nodes);
};
