import type { CardAsk } from "@contracts/agent/CardAsk";
import type { RailNode } from "@contracts/agent/RailNode";
import { descendantsOf, type RailSource } from "./railTopology";

const asksOf = (node: RailNode): CardAsk[] => node.kind === "agent" ? node.card_asks ?? [] : [];

export const cardAsksBelow = (source: RailSource, id: string, self: RailNode | undefined) =>
  [...(self ? [self] : []), ...descendantsOf(source, id)].flatMap(node => asksOf(node).length ? [{ node, asks: asksOf(node) }] : []);

export const openAskCount = (source: RailSource, node: RailNode): number =>
  cardAsksBelow(source, node.id, node).reduce((sum, each) => sum + each.asks.filter(ask => ask.state === "open").length, 0);
