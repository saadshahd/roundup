import { createMemo, type Accessor } from "solid-js";
import type { TodoRow } from "@contracts/todo/TodoRow";

import type { ConnectedProject } from "../state/connectedProject";
import { shelfScope } from "../shelf/scope";
import type { TodosState } from "./state";
import { openTodos } from "./todoView";

export const shownTodos = (connected: ConnectedProject, todos: TodosState): Accessor<TodoRow[]> => {
  const scope = shelfScope(connected);

  return createMemo(() => openTodos(todos.all()).filter(todo => todo.id < 0 || (scope.includes(todo.home, todo.creator, todo.owner) || (todo.creator.kind === "agent" && todo.creator.id === connected.padsOwner()))));
};
