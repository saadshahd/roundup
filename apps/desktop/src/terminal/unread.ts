import { createSignal, untrack } from "solid-js";
import type { ConnectedProject } from "../state/connectedProject";
import { isWorkstreamChild } from "../state/railTopology";
import { VIEWED, type Handles } from "./handles";

export type Unread = {
  mark(id: string): void;
  unseen(id: string): boolean;
  viewing(id: string, on: boolean): void;
  viewedInBubble(id: string): boolean;
};

type Deps = {
  rail: Pick<ConnectedProject["rail"], "nodes" | "terminals" | "setPrinted">;
  handles: Handles;
  inPane: (id: string) => boolean;
};

const withId = (ids: ReadonlySet<string>, id: string, on: boolean): ReadonlySet<string> => new Set([...ids].filter(each => each !== id).concat(on ? id : []));

export const createUnread = ({ rail, handles, inPane }: Deps): Unread => {
  const [bubbled, setBubbled] = createSignal<ReadonlySet<string>>(new Set(), { ownedWrite: true });

  const ofChild = (owner: string | null): boolean => rail.nodes.some(node => node.id === owner && isWorkstreamChild(rail.nodes, node));

  return {
    mark: id => { if (!handles.flag(id, VIEWED) && !inPane(id)) rail.setPrinted(id, true); },
    unseen: id => {
      const terminal = rail.terminals().find(each => each.id === id);

      return terminal?.printed === true && !bubbled().has(id) && !inPane(id) && !ofChild(terminal.owner);
    },
    viewing: (id, on) => {
      const was = untrack(bubbled).has(id);

      handles.set(id, VIEWED, on);

      if (on || was) rail.setPrinted(id, false);

      if (on !== was) setBubbled(ids => withId(ids, id, on));
    },
    viewedInBubble: id => bubbled().has(id),
  };
};
