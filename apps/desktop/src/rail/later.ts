import type { AppSeam } from "../app/seam";
import type { RailNode } from "@contracts/agent/RailNode";
import type { RailState } from "../state/rail";
import { copy } from "./copy";
import { railCommand } from "./railCommands";

export const canLater = (node: RailNode): boolean => node.kind === "agent" || (node.parent === null && node.kind !== "extension");

export const setLater = (app: Pick<AppSeam, "rpc">, rail: Pick<RailState, "draw" | "refresh" | "commandFailure">, ids: readonly string[], later: boolean) =>
  railCommand(rail, {
    item: ids[0] ?? "",
    draw: () => rail.draw(tree => tree.map(node => ids.includes(node.id) ? { ...node, later } : node)),
    call: () => app.rpc("rail.setLater", { ids: [...ids], later }),
  });

/** RLT1: a node inside a deferred item moves with it, so it offers no move of its own. */
const underLater = (rail: Pick<RailState, "topology">, node: RailNode): boolean => {
  const tree = rail.topology();

  return node.parent !== null && tree.deferred[tree.index.get(node.parent) ?? -1] === true;
};

export const laterEntry = (app: Pick<AppSeam, "rpc">, rail: Pick<RailState, "draw" | "refresh" | "commandFailure" | "topology">, nodes: readonly RailNode[]): { id: string; label: string; run: () => void }[] => {
  if (!nodes.every(node => canLater(node) && !underLater(rail, node))) return [];
  const back = nodes.every(node => node.later === true);

  return [{ id: back ? "move-back-from-later" : "move-to-later", label: back ? copy.moveBackFromLater : copy.moveToLater, run: () => { void setLater(app, rail, nodes.map(node => node.id), !back); } }];
};
