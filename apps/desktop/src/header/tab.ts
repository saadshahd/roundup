import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import type { AttentionEntry } from "../rail/attention";
import { copy } from "./copy";

export type StripTab = {
  path: string;
  name: string;
  base?: string | undefined;
  exitText: string | null;
  causes: Cause[];
  needsYou: number;
  error: number;
  busy: boolean;
  running: string[];
  live?: number;
  exited?: number;
};

export type Cause = { kind: "exit" | "agent" | "terminal"; id: string; text: string };

export type Mark = "error" | "needs-you";

export const markOf = (tab: StripTab): Mark | null => (tab.exitText !== null || tab.error > 0 ? "error" : tab.needsYou > 0 ? "needs-you" : null);

export const MARKS: Record<Mark, { label: string; tone: "red" | "amber" }> = {
  error: { label: copy.error, tone: "red" },
  "needs-you": { label: copy.needsYou, tone: "amber" },
};

const TAIL = 3;

export const nameParts = (name: string): [string, string] => {
  const chars = Array.from(new Intl.Segmenter().segment(name), (part) => part.segment);

  return chars.length <= 8 ? [name, ""] : [chars.slice(0, -TAIL).join(""), chars.slice(-TAIL).join("")];
};

export const causesOf = (exit: "exited" | "notRunning" | null, entries: readonly AttentionEntry[], nameOfTerminal: (terminal: TerminalInfo) => string): Cause[] => [
  ...(exit === null ? [] : [{ kind: "exit" as const, id: "", text: exit === "notRunning" ? copy.daemonNotRunning : copy.daemonExited }]),
  ...entries.map((entry): Cause => {
    const what = entry.status.kind === "error" ? copy.errored : copy.needsYouLower;

    return entry.kind === "agent" ? { kind: "agent", id: entry.node.id, text: `${entry.node.name} ${what}` } : { kind: "terminal", id: entry.terminal.id, text: `${nameOfTerminal(entry.terminal)} ${what}` };
  }),
];
