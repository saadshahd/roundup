import type { ExtensionState } from "@contracts/agent/ExtensionState";

export const isDown = (state: ExtensionState): boolean => state === "stopped" || state === "refused";
