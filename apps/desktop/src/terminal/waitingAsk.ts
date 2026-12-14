import type { RailNode } from "@contracts/agent/RailNode";
import type { PadRow } from "@contracts/pad/PadRow";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";

const DIRECTION = /[‪-‮⁦-⁩]/g;

const LIMIT = 60;

const ASKS = /^asks:\s*/;

const clean = (text: string | null | undefined): string => (text ?? "").replace(DIRECTION, "").replace(/\s+/g, " ").trim();

export const cut = (text: string): string => {
  const letters = [...text];

  return letters.length <= LIMIT ? text : `${letters.slice(0, LIMIT - 1).join("").trimEnd()}…`;
};

/** WC2: the first present of the Program status, the open Pad need and the `needs-you` label. */
export const waitingAsk = (agent: Extract<RailNode, { kind: "agent" }>, terminals: readonly TerminalInfo[], pads: readonly PadRow[]): string => {
  const program = clean(terminals.find(terminal => terminal.id === agent.terminal_id)?.status?.label);
  const need = clean(pads.flatMap(pad => pad.need?.by.id === agent.id ? [pad.need] : []).sort((a, b) => b.at - a.at)[0]?.why);
  const label = clean(agent.status?.label).replace(ASKS, "");

  return cut(program || need || label);
};
