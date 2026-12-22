import type { RailNode } from "@contracts/agent/RailNode";

export type DoorNode = Extract<RailNode, { kind: "workstream" | "agent" }>;

export const isDoor = (node: RailNode): node is DoorNode => node.kind === "workstream" || node.kind === "agent";

export const doorAttempt = (node: RailNode) => (isDoor(node) ? node.attempt : null);

export const attemptAfter = (node: RailNode, than: string | null | undefined) => {
  const attempt = doorAttempt(node);

  return attempt !== null && BigInt(attempt) > BigInt(than ?? "0");
};

export const isYolo = (node: RailNode) => isDoor(node) && node.yolo;

export const hasConversation = (node: RailNode) => isDoor(node) && node.has_conversation;

export const doorStatus = (node: RailNode | null | undefined) => (node && isDoor(node) ? node.status : null);

export const doorTerminalId = (node: RailNode | null | undefined) => (node && isDoor(node) ? node.terminal_id ?? null : null);
