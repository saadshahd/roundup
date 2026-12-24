import { padTitle } from "../pads/padCutTitle";
import { doorStatus, isDoor } from "../state/doorNode";
import type { RailNode } from "@contracts/agent/RailNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import type { TodoRow } from "@contracts/todo/TodoRow";
import type { PadRow } from "@contracts/pad/PadRow";
import type { SearchHit } from "@contracts/search/SearchHit";
import type { ActionRow } from "@contracts/action/ActionRow";
import type { CapturedAction } from "../keys/registry";
import { ACTION_ROWS } from "../keys/chords";
import { nameOf } from "../bubbles/places";
import { flatten, isNumber, namesHolding, namesNear, type Name } from "./names";
import { thingOf } from "./textSearch";

export type Thing = Name & (
  | { kind: "node"; node: RailNode; home: string }
  | { kind: "terminal"; terminal: TerminalInfo; home: string }
  | { kind: "todo"; id: string; done: boolean }
  | { kind: "pad"; name: string }
  | { kind: "action"; action: CapturedAction }
  | { kind: "user"; name: string }
);

export type Row = { value: string; label: string; hit?: SearchHit; end?: string } & (
  | { kind: "thing"; thing: Thing }
  | { kind: "gone"; hit: SearchHit }
  | { kind: "make" }
  | { kind: "retry" }
);

const ORDER = { node: 0, terminal: 0, pad: 1, todo: 2, action: 3, user: 3, done: 4 } as const;

const workstreamOf = (nodes: readonly RailNode[]) => {
  const parents = new Map(nodes.map(node => [node.id, { name: node.name, parent: "parent" in node ? node.parent : null }]));

  const topOf = (id: string): string => {
    const parent = parents.get(id)?.parent;

    return parent == null || !parents.has(parent) ? id : topOf(parent);
  };

  return (id: string | null): string => id === null ? "" : parents.get(topOf(id))?.name ?? "";
};

export const nodeThings = (nodes: readonly RailNode[]): Thing[] => {
  const home = workstreamOf(nodes);

  return nodes.flatMap((node): Thing[] => {
    if (node.kind === "extension") return [];
    const top = home(node.id);

    return [{ kind: "node", value: node.id, node, home: top === node.name ? "" : top, label: node.name, flat: flatten(node.name), order: ORDER.node, at: doorStatus(node)?.since ?? 0 }];
  });
};

export const terminalThings = (nodes: readonly RailNode[], terminals: readonly TerminalInfo[]): Thing[] => {
  const panes = new Set(nodes.flatMap(node => isDoor(node) && node.terminal_id !== null ? [node.terminal_id] : []));
  const home = workstreamOf(nodes);

  return terminals.flatMap((terminal): Thing[] => {
    if (terminal.owner === null || panes.has(terminal.id)) return [];
    const label = nameOf(terminal);

    return [{ kind: "terminal", value: `terminal:${terminal.id}`, terminal, home: home(terminal.owner), label, flat: flatten(label), order: ORDER.terminal, at: terminal.status?.since ?? 0 }];
  });
};

export const todoThings = (todos: readonly TodoRow[]): Thing[] => todos
  .map(todo => ({ kind: "todo", value: `todo:${todo.id}`, id: String(todo.id), number: String(todo.id), done: todo.done, label: todo.title, flat: flatten(todo.title), order: todo.done ? ORDER.done : ORDER.todo, at: todo.updated_at }));

export const padThings = (nodes: readonly RailNode[], pads: readonly PadRow[]): Thing[] => pads.map(pad => {
  const label = padTitle(pad, nodes);

  return { kind: "pad", value: `pad:${pad.name}`, name: pad.name, label, flat: `${flatten(label)}${label === pad.name ? "" : flatten(pad.name)}`, order: ORDER.pad, at: pad.updated_at };
});

export const actionThings = (actions: readonly CapturedAction[], user: readonly ActionRow[]): Thing[] => {
  const builtIn = new Set(ACTION_ROWS.map(row => row.name));

  return [
    ...actions.map((action, at): Thing => ({ kind: "action", value: action.value, action, label: action.label, flat: flatten(action.label), order: ORDER.action, at: -at })),
    ...user.flatMap((row, at): Thing[] => builtIn.has(row.name) || row.args.some(arg => arg.required) ? []
      : [{ kind: "user", value: `action:user:${row.name}`, name: row.name, label: row.label, flat: flatten(row.label), order: ORDER.user, at: -actions.length - at }]),
  ];
};

const rowOf = (thing: Thing, more: Pick<Row, "hit" | "end"> = {}): Row => ({ value: thing.value, label: thing.label, kind: "thing", thing, ...more });

export const openingRows = (nodes: readonly RailNode[], selected: string | null): Row[] => {
  const waiting = new Set(nodes.flatMap(node => doorStatus(node)?.kind === "needs-you" ? [node.id] : []));
  const first = (thing: Thing) => waiting.has(thing.value) ? 0 : 1;

  return nodeThings(nodes).sort((a, b) => first(a) - first(b) || b.at - a.at).flatMap(thing => thing.value === selected ? [] : [rowOf(thing)]);
};

export const rowsNamed = (things: readonly Thing[], query: string): Row[] => namesHolding(things, query)
  .map(thing => rowOf(thing, isNumber(thing, query) ? { end: `#${thing.number}` } : {}));

export const NEAR_ROWS = 9;

export const rowsNear = (things: readonly Thing[], query: string): Row[] => namesNear(things, query).slice(0, NEAR_ROWS).map(thing => rowOf(thing));

const valueOf = (hit: SearchHit): string => hit.kind === "agent" ? hit.id : thingOf(hit);

const thingFound = (hit: SearchHit): Thing | undefined => {
  const name = { value: thingOf(hit), label: hit.title, flat: "", at: 0 };

  if (hit.kind === "pad") return { ...name, kind: "pad", name: hit.id, order: ORDER.pad };

  return hit.kind === "todo" ? { ...name, kind: "todo", id: hit.id, done: false, order: ORDER.todo } : undefined;
};

export const rowsFound = (hits: readonly SearchHit[], things: ReadonlyMap<string, Thing>, shown: ReadonlySet<string>): Row[] => hits.flatMap((hit): Row[] => {
  const value = valueOf(hit);
  const thing = things.get(value) ?? thingFound(hit);

  if (shown.has(value)) return [];

  return [thing ? rowOf(thing, { hit }) : { kind: "gone", value: `gone:${hit.id}`, label: hit.title, hit }];
});
