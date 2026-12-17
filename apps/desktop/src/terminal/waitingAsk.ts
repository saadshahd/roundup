import { copy } from "./copy";
import type { RailNode } from "@contracts/agent/RailNode";
import type { PadRow } from "@contracts/pad/PadRow";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";

const DIRECTION = /[‪-‮⁦-⁩]/g;

const QUESTION = /\?$/;

const ASKS = /^asks:\s*/;

const clean = (text: string | null | undefined): string => (text ?? "").replace(DIRECTION, "").replace(/\s+/g, " ").trim();

const PERMISSION = /^(Approve\s+)?([A-Za-z][\w-]*):\s+(.+)$/;

const SHELL = new Set<string>(copy.shellTools);

const FILE_VERB = new Map(Object.entries(copy.askVerbs));

const TOOLS = new Set<string>([...SHELL, ...FILE_VERB.keys(), copy.mcpTool]);

const WRAPPERS = new Set(["sudo", "env", "command", "time", "nohup"]);

const leadingWords = (command: string): string[] => {
  const words = command.split(/&&|\|\||[;|\n]/).flatMap(segment => {
    const word = segment.trim().split(/\s+/).find(token => !/^\w+=/.test(token) && !WRAPPERS.has(token));

    return word ? [word.replace(/^.*\//, "")] : [];
  });

  return [...new Set(words)];
};

export const summarizeAsk = (ask: string): string => {
  const match = PERMISSION.exec(ask);

  if (!match) return ask;
  const [, approve, tool = "", detail = ""] = match;

  if (!approve && !TOOLS.has(tool)) return ask;

  if (SHELL.has(tool)) {
    const words = leadingWords(detail);

    return words.length ? copy.askRun(words.join(", ")) : copy.askRunCommand;
  }

  return FILE_VERB.get(tool) ?? copy.askUse(tool === "McpTool" ? detail.replace(/^.*\//, "") : tool);
};

export const waitingAsk = (agent: Extract<RailNode, { kind: "agent" }>, terminals: readonly TerminalInfo[], pads: readonly PadRow[]): string => {
  const program = clean(terminals.find(terminal => terminal.id === agent.terminal_id)?.status?.label);
  const need = clean(pads.flatMap(pad => pad.need?.by.id === agent.id ? [pad.need] : []).sort((a, b) => b.at - a.at)[0]?.why);
  const label = clean(agent.status?.label).replace(ASKS, "");
  const statement = clean(agent.status?.waiting?.ask);
  const question = clean(agent.status?.waiting?.was_doing);
  const record = QUESTION.test(question) && !QUESTION.test(statement) ? question : statement;

  return summarizeAsk(record || program) || need || label;
};

export const waitingRecord = (agent: Extract<RailNode, { kind: "agent" }>) => {
  const record = agent.status?.waiting;
  const keys = (record?.keys ?? []).map(clean).filter(Boolean).join(" / ");

  return { weight: record?.weight ?? "deep", keys };
};
