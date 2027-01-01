import { copy } from "../copy";
import type { RailNode } from "@contracts/agent/RailNode";
import type { PadRow } from "@contracts/pad/PadRow";
import type { TodoRow } from "@contracts/todo/TodoRow";
import type { AppSeam } from "../../app/seam";

export type Removal = {
  removedIds: string[];
  goes: { agents: string[]; running: number; openTodos: number; doneTodos: number; pads: number };
  unread: ("todo" | "pad")[];
};

const below = (nodes: readonly RailNode[], id: string): RailNode[] =>
  nodes.filter((node) => node.parent === id).flatMap((child) => [child, ...below(nodes, child.id)]);

export type Known = { todos: readonly TodoRow[]; pads: readonly PadRow[] };

const readKnown = async (app: AppSeam) => {
  const [todoRead, padRead] = await Promise.allSettled([app.rpc("todo.list", null), app.rpc("pad.list", null)]);
  const todos: readonly TodoRow[] = todoRead.status === "fulfilled" ? todoRead.value : [];
  const pads: readonly PadRow[] = padRead.status === "fulfilled" ? padRead.value : [];
  const unread: Removal["unread"] = [...(todoRead.status === "rejected" ? ["todo" as const] : []), ...(padRead.status === "rejected" ? ["pad" as const] : [])];

  return { todos, pads, unread };
};

export const judgeRemoval = async (app: AppSeam, nodes: readonly RailNode[], id: string, known: Known | null = null): Promise<Removal> => {
  const { todos, pads, unread } = known ? { ...known, unread: [] } : await readKnown(app);
  const descendants = below(nodes, id);
  const agents = descendants.filter(node => node.kind === "agent");
  const homed = todos.filter((each: TodoRow) => each.home === id);

  return {
    removedIds: descendants.filter(node => node.kind !== "group").map(node => node.id),
    goes: {
      agents: agents.map(node => node.name),
      running: agents.filter(node => ["working", "needs-you", "blocked"].includes(node.status?.kind ?? "")).length,
      openTodos: homed.filter(each => !each.done).length,
      doneTodos: homed.filter(each => each.done).length,
      pads: pads.filter((each: PadRow) => each.home === id).length,
    },
    unread,
  };
};

export const goesLine = ({ goes }: Removal, name: string) =>
  copy.goes([name, ...goes.agents, ...(goes.openTodos ? [copy.openTodoCount(goes.openTodos)] : []), ...(goes.doneTodos ? [copy.doneTodoCount(goes.doneTodos)] : []), ...(goes.pads ? [copy.removalPadCount(goes.pads)] : [])].join(", "));

export const removalQuestion = (removal: Removal, name: string) => ({
  title: copy.removeWorkstreamQuestion(name),
  message: [goesLine(removal, name), ...removal.unread.map(list => copy.listUnread(list))].join("\n"),
  okLabel: copy.remove,
  cancelLabel: copy.keep,
});
