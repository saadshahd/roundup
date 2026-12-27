import { focusTarget } from "../keys/focus";
import type { ConnectedProject } from "../state/connectedProject";
import type { TodosState } from "./state";
import { sameOwner } from "../shelf/scope";
import type { Actor } from "@contracts/Actor";

const railRowAt = (x: number, y: number) => {
  const within = (element: Element) => {
    const box = element.getBoundingClientRect();

    return x >= box.left && x < box.right && y >= box.top && y < box.bottom;
  };

  const rail = focusTarget("rail.region");

  return rail && within(rail) ? [...rail.querySelectorAll<HTMLElement>(".rail-row[data-id]")].find(within) : undefined;
};

export const todoDropTargets = (connected: ConnectedProject, todos: TodosState) => {
  const nodeAt = (x: number, y: number) => {
    const element = railRowAt(x, y);
    const node = element && connected.rail.nodes.find(node => node.id === element.dataset.id);

    return element && node && { element, node };
  };

  return {
    home: (id: number, x: number, y: number) => {
      const at = nodeAt(x, y);

      return at?.node.kind === "workstream" && at.node.id !== todos.byId().get(id)?.home ? { element: at.element, home: at.node.id } : null;
    },
    owner: (id: number, x: number, y: number) => {
      const at = nodeAt(x, y);
      const own = todos.byId().get(id);

      if (at?.node.kind !== "agent" || !own) return null;
      const owner: Actor = { kind: "agent", id: at.node.id, parent: null };

      return sameOwner(owner, own.owner) ? null : { element: at.element, attribute: "data-todo-drop", owner };
    },
  };
};
