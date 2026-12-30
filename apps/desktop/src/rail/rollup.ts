import type { Kind } from "@contracts/Kind";
import type { WorkstreamState } from "@contracts/agent/WorkstreamState";
import type { RailNode } from "@contracts/agent/RailNode";
import { byUrgency } from "../ink/glyph";
import { attentionCounts, raisesAttention, statusOf } from "./attention";
import { agentKindsBelow } from "./layout";
import { descendantsOf, isFoldable, isTodoGroup, type RailSource } from "../state/railTopology";
import { appSettings } from "../settings/preferences";

type Dismissed = (node: RailNode) => boolean;

const STATE_KIND: Record<WorkstreamState, Kind | undefined> = { "needs-you": "needs-you", error: "error", stalled: "working", working: "working", waiting: "blocked", idle: undefined, settled: undefined };

const stateKind = (source: RailSource, node: RailNode, dismissed: Dismissed): Kind | undefined => {
  const own = dismissed(node) ? "idle" : statusOf(node)?.kind;
  const shown = STATE_KIND[(node.kind === "workstream" ? node.workstream_state : undefined) ?? "idle"];

  if (shown === undefined) return undefined;

  const urgent = shown === "error" || shown === "needs-you";

  return urgent && shown !== own && !agentKindsBelow(source, node.id, dismissed).includes(shown) ? undefined : shown;
};

export const rowKind = (source: RailSource, node: RailNode, dismissed: Dismissed, folded: boolean): Kind | null => {
  const container = isFoldable(node);

  if (isTodoGroup(node)) return folded ? byUrgency(agentKindsBelow(source, node.id, dismissed, each => each.kind === "agent" && each.status?.kind === "done")).at(0) ?? "blocked" : null;

  const below = node.kind === "workstream" && folded && node.workstream_state !== undefined ? [stateKind(source, node, dismissed)] : container && folded ? agentKindsBelow(source, node.id, dismissed) : [];

  return byUrgency([dismissed(node) ? "idle" as const : statusOf(node)?.kind, ...below].filter((kind): kind is Kind => kind !== undefined))[0] ?? null;
};

export const markKind = (kind: Kind | null): Kind => kind ?? "idle";

export const rowUnread = (source: RailSource, node: RailNode, unseen: (id: string) => boolean, folded: boolean): boolean =>
  unseen(node.id) || (isFoldable(node) && folded && descendantsOf(source, node.id).some(each => unseen(each.id)));

export const rowAttention = (source: RailSource, node: RailNode, dismissed: Dismissed) => {
  const counts = attentionCounts([node, ...descendantsOf(source, node.id)].flatMap(each => raisesAttention(each) && !dismissed(each) ? [{ status: statusOf(each) }] : []));

  return appSettings().stateAlerts.error.badge ? counts : { ...counts, error: 0 };
};
