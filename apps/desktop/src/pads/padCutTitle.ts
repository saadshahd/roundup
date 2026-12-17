import type { PadRow } from "@contracts/pad/PadRow";
import type { RailNode } from "@contracts/agent/RailNode";
import { copy } from "./copy";

export const padTitle = (pad: PadRow, nodes: readonly RailNode[]): string => {
  const id = /^note-(.+)$/.exec(pad.name)?.[1];
  const agent = id === undefined ? undefined : nodes.find(node => node.kind === "agent" && node.id === id);

  return agent ? copy.pickupNote(agent.name) : pad.name;
};
