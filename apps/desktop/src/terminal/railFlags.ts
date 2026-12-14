import { createMemo } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import type { ConnectedProject } from "../state/connectedProject";
import { isDoor } from "../state/doorNode";
import { createHandles, EXITED, PRESENT, type Handles, type IndexMap } from "./handles";

type Rail = ConnectedProject["rail"];

const doorsOf = (rail: Rail) => createMemo(() => new Map(rail.topology().nodes.flatMap((node): [string, RailNode][] => (isDoor(node) && node.terminal_id !== null ? [[node.terminal_id, node]] : []))));

const exitOf = (rail: Rail, node: RailNode | undefined, id: string): boolean => node === undefined ? rail.exitedIds().has(id) : rail.exitOf(node) !== null;

export const createRailHandles = (rail: Rail) => {
  const doors = doorsOf(rail);

  const handles: Handles = createHandles((id) => {
    const node = doors().get(id);

    handles.set(id, PRESENT, node !== undefined || rail.terminals().some((terminal) => terminal.id === id));
    handles.set(id, EXITED, exitOf(rail, node, id));
  });

  return { handles, doors };
};

export const createRailFlags = (rail: Rail, { handles, doors }: ReturnType<typeof createRailHandles>, holders: IndexMap<unknown>) => {
  let epoch = 0;

  const railFlags = createMemo(() => {
    const byId = doors();
    const listed = new Set(rail.terminals().map((terminal) => terminal.id));

    rail.exitedIds();

    for (const id of handles.ids()) {
      const node = byId.get(id);
      const here = node !== undefined || listed.has(id);

      if (handles.flag(id, PRESENT) && !here && !holders.has(id)) { handles.drop(id); epoch += 1; continue; }

      if (handles.set(id, PRESENT, here)) epoch += 1;

      if (handles.set(id, EXITED, exitOf(rail, node, id))) epoch += 1;
    }

    return epoch;
  });

  const exited = (id: string): boolean => {
    railFlags();
    handles.claim(id);

    return handles.flag(id, EXITED);
  };

  const present = (id: string): boolean => {
    railFlags();
    handles.claim(id);

    return handles.flag(id, PRESENT);
  };

  return { exited, present };
};
