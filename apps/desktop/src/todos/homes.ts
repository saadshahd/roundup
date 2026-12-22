import { copy } from "./copy";
import type { RailNode } from "@contracts/agent/RailNode";
import { isWorkstream, railOrder } from "../state/railTopology";

export type Home = { home: string | null; name: string };

const PROJECT_ROOT = copy.projectRoot;

export const homeNameOf = (nodes: readonly RailNode[], home: string | null): string =>
  nodes.find((node) => node.id === home && isWorkstream(node))?.name ?? PROJECT_ROOT;

export const homesToOffer = (nodes: readonly RailNode[], current: string | null): Home[] => {
  const workstreams = railOrder(nodes).filter(isWorkstream);
  const offers: Home[] = [{ home: null, name: PROJECT_ROOT }, ...workstreams.map((workstream) => ({ home: workstream.id, name: workstream.name }))];
  const present = nodes.some((node) => node.id === current && isWorkstream(node)) ? current : null;

  return offers.filter((offer) => offer.home !== present);
};
