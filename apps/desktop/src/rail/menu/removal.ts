import { copy } from "../copy";
import type { RailNode } from "@contracts/agent/RailNode";
import type { PadRow } from "@contracts/pad/PadRow";
import type { TodoRow } from "@contracts/todo/TodoRow";
import type { AppSeam } from "../../app/seam";

export type Stay = { name: string; reason: string };

export type Removal = {
  removedIds: string[];
  affectedIds: string[];
  goes: { agents: string[]; todos: number; pads: number };
  stays: { agents: Stay[]; todos: number; pads: number };
  unread: ("todo" | "pad")[];
};

const FINISHED = new Set(["done", "error"]);

const below = (nodes: readonly RailNode[], id: string): RailNode[] =>
  nodes.filter((node) => node.parent === id).flatMap((child) => [child, ...below(nodes, child.id)]);

export type Known = { todos: readonly TodoRow[]; pads: readonly PadRow[] };

export const judgeRemoval = async (app: AppSeam, nodes: readonly RailNode[], id: string, selected: ReadonlySet<string> = new Set(), known: Known | null = null): Promise<Removal> => {
  const [todoRead, padRead] = known
    ? [{ status: "fulfilled" as const, value: known.todos }, { status: "fulfilled" as const, value: known.pads }]
    : await Promise.allSettled([app.rpc("todo.list", null), app.rpc("pad.list", null)]);

  const todos: readonly TodoRow[] = todoRead.status === "fulfilled" ? todoRead.value : [];
  const pads: readonly PadRow[] = padRead.status === "fulfilled" ? padRead.value : [];
  const removal: Removal = { affectedIds: below(nodes, id).map(node => node.id), removedIds: [], goes: { agents: [], todos: 0, pads: 0 }, stays: { agents: [], todos: 0, pads: 0 }, unread: [...(todoRead.status === "rejected" ? ["todo" as const] : []), ...(padRead.status === "rejected" ? ["pad" as const] : [])] };
  const staying = new Set<string>();

  for (const node of below(nodes, id)) {
    if (node.kind === "group") continue;

    if (node.kind !== "agent") {
      removal.removedIds.push(node.id);
      continue;
    }

    const reason = selected.has(node.id) || FINISHED.has(node.status?.kind ?? "") ? null : copy.running;

    if (reason === null) {
      removal.goes.agents.push(node.name);
      removal.removedIds.push(node.id);
    } else {
      removal.stays.agents.push({ name: node.name, reason });
      staying.add(node.id);
    }
  }

  for (const todo of todos.filter((each: TodoRow) => each.home === id)) {
    if (todo.done) removal.goes.todos += 1;
    else removal.stays.todos += 1;
  }

  removal.goes.pads += pads.filter((each: PadRow) => each.home === id).length;

  return removal;
};

export const goesLine = ({ goes }: Removal, name: string) =>
  copy.goes([name, ...goes.agents, ...(goes.todos ? [copy.doneTodoCount(goes.todos)] : []), ...(goes.pads ? [copy.removalPadCount(goes.pads)] : [])].join(", "));

export const staysLine = ({ stays }: Removal) => {
  const list = [...stays.agents.map(agent => agent.name), ...(stays.todos ? [copy.openTodoCount(stays.todos)] : []), ...(stays.pads ? [copy.removalPadCount(stays.pads)] : [])].join(", ");

  return list === "" ? null : copy.staysRemoveThis(list);
};

export const removalQuestion = (removal: Removal, name: string) => {
  const stays = staysLine(removal);

  const summary = {
    title: copy.removeWorkstreamQuestion(name),
    message: [goesLine(removal, name), stays, ...removal.unread.map(list => copy.listUnread(list))].filter(Boolean).join("\n"),
    cancelLabel: copy.keep,
  };

  return stays
    ? { ...summary, thisLabel: copy.removeThis, allLabel: copy.removeAll }
    : { ...summary, okLabel: copy.remove };
};
