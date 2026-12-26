import type { PickUpResult } from "@contracts/agent/PickUpResult";
import type { RailNode } from "@contracts/agent/RailNode";
import { CONFLICT_CODE, RpcError } from "../app/seam";

export const refuseFailedPickUps = (result: PickUpResult, nodes: readonly RailNode[]) => {
  if (!("failed" in result) || result.failed.length === 0) return;

  throw new RpcError(CONFLICT_CODE, result.failed.map(({ id, error }) => `${nodes.find(node => node.id === id)?.name ?? id}: ${error}`).join("; "));
};
