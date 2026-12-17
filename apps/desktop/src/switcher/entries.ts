import { padTitle } from "../pads/padCutTitle";
import { isDoor } from "../state/doorNode";
import { single } from "fuzzysort";
import type { RailNode } from "@contracts/agent/RailNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import type { TodoRow } from "@contracts/todo/TodoRow";
import type { PadRow } from "@contracts/pad/PadRow";
import type { SearchHit } from "@contracts/search/SearchHit";
import { railOrder } from "../state/railTopology";
import type { ActionRow } from "@contracts/action/ActionRow";
import { ACTION_ROWS } from "../keys/chords";
import { nameOf } from "../bubbles/places";

/** One row of the Switcher: a Rail node, or a Terminal with no Kind that names the Workstream owning it, or a Todo or Pad (U5240b), or a text match the Daemon found (U7707a). */
export type Entry = { value: string; label: string } & (
  | { kind: "node"; node: RailNode }
  | { kind: "terminal"; terminal: TerminalInfo; owner: string }
  | { kind: "todo"; todo: TodoRow; owner: string }
  | { kind: "pad"; pad: PadRow; owner: string }
  | { kind: "user" }
  | { kind: "found"; hit: SearchHit }
);

const urgency = (entry: Entry): number => {
  const kind = (entry.kind === "node" ? isDoor(entry.node) ? entry.node.status : undefined : entry.kind === "terminal" ? entry.terminal.status : undefined)?.kind;

  return kind === "error" ? 0 : kind === "needs-you" ? 1 : 2;
};

/** U529: error, then needs-you, then Rail order; Terminals follow in start order, each among the Agents by the Kind its program reported (PS11.3). Terminals that are an Agent's own screen, or have no owner, are not entries. */
export const entriesOf = (nodes: readonly RailNode[], terminals: readonly TerminalInfo[]): Entry[] => {
  const panes = new Set(nodes.flatMap((node) => !isDoor(node) || node.terminal_id === null ? [] : [node.terminal_id]));
  const rows: Entry[] = railOrder(nodes).map((node) => ({ value: node.id, label: node.name, kind: "node", node }));

  const own: Entry[] = terminals
    .filter((terminal) => terminal.owner !== null && !panes.has(terminal.id))
    .toSorted((a, b) => Number(a.id) - Number(b.id))
    .map((terminal) => ({
      value: `terminal:${terminal.id}`,
      label: nameOf(terminal),
      kind: "terminal",
      terminal,
      owner: nodes.find((node) => node.id === terminal.owner)?.name ?? "",
    }));

  return [...rows, ...own].map((entry, at) => ({ entry, at })).sort((a, b) => urgency(a.entry) - urgency(b.entry) || a.at - b.at).map(({ entry }) => entry);
};

/** Z3788b: blank queries retain domain order; fuzzy matches rank stably within each group. */
export const matching = <T extends { label: string }>(entries: readonly T[], text: string): T[] => {
  const needle = text.trim();

  if (!needle) return [...entries];

  return entries
    .flatMap(entry => {
      const match = single(needle, entry.label);

      return match ? [{ entry, score: match.score }] : [];
    })
    .sort((a, b) => b.score - a.score)
    .map(({ entry }) => entry);
};

const contains = (text: string, needle: string): boolean => text.toLowerCase().includes(needle.toLowerCase());

/** U5240b: the open Todos, then the Pads, whose title contains the trimmed query, each in the order its list gives, with the name of the Workstream that is its home. Nothing for a blank query. */
export const itemsMatching = (nodes: readonly RailNode[], todos: readonly TodoRow[], pads: readonly PadRow[], text: string): Entry[] => {
  const needle = text.trim();

  if (!needle) return [];

  const owner = (home: string | null) => nodes.find((node) => node.id === home)?.name ?? "";

  return [
    ...todos.flatMap((todo): Entry[] => (!todo.done && contains(todo.title, needle) ? [{ value: `todo:${todo.id}`, label: todo.title, kind: "todo", todo, owner: owner(todo.home) }] : [])),
    ...pads.flatMap((pad): Entry[] => (contains(padTitle(pad, nodes), needle) || contains(pad.name, needle) ? [{ value: `pad:${pad.incarnation}`, label: padTitle(pad, nodes), kind: "pad", pad, owner: owner(pad.home) }] : [])),
  ];
};

/** UA9, UA12: the Daemon's User actions the Switcher shows, in its order: none that needs an argument, none named like a built-in action. */
export const userActionsOf = (rows: readonly ActionRow[]): Entry[] => {
  const builtIn = new Set(ACTION_ROWS.map(row => row.name));

  return rows.flatMap((row): Entry[] => (builtIn.has(row.name) || row.args.some(arg => arg.required) ? [] : [{ value: `${USER_PREFIX}${row.name}`, label: row.label, kind: "user" }]));
};

export const USER_PREFIX = "action:user:";
