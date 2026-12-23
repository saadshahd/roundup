import type { RailNode } from "@contracts/agent/RailNode";
import { descendantsOf, type RailSource } from "../state/railTopology";

export const alertLevel = (nodes: RailSource, node: RailNode) => {
  if (node.kind === "agent") return node.alert_level ?? "default";
  const agents = [node, ...descendantsOf(nodes, node.id)].filter(each => each.kind === "agent" || (each.kind === "workstream" && each.attempt !== null));
  const first = agents[0]?.alert_level ?? "default";

  return agents.length && agents.every(each => (each.alert_level ?? "default") === first) ? first : null;
};
