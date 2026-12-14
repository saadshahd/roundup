import { createMemo } from "solid-js";
import type { ConnectedProject } from "../state/connectedProject";
import { isDoor } from "../state/doorNode";
import { createHandles, EXITED, PRESENT, type Handles, type IndexMap } from "./handles";

export const createRailHandles = (rail: ConnectedProject["rail"]) => {
  const handles: Handles = createHandles((id) => {
    const node = rail.nodes.find((candidate) => isDoor(candidate) && candidate.terminal_id === id);
    const exit = node === undefined ? rail.terminalExit(id) : rail.exitOf(node);

    handles.set(id, PRESENT, node !== undefined || rail.terminals().some((terminal) => terminal.id === id));
    handles.set(id, EXITED, exit !== null);
  });

  return handles;
};

export const createRailFlags = (rail: ConnectedProject["rail"], handles: Handles, holders: IndexMap<unknown>) => {
  let epoch = 0;

  const railFlags = createMemo(() => {
    const doors = new Map(rail.nodes.flatMap((node) => (isDoor(node) && node.terminal_id !== null ? [[node.terminal_id, node] as const] : [])));

    const listed = new Set(rail.terminals().map((terminal) => terminal.id));

    for (const id of handles.ids()) {
      const node = doors.get(id);
      const here = node !== undefined || listed.has(id);
      const exit = node === undefined ? rail.terminalExit(id) : rail.exitOf(node);

      if (handles.flag(id, PRESENT) && !here && !holders.has(id)) { handles.drop(id); epoch += 1; continue; }

      if (handles.set(id, PRESENT, here)) epoch += 1;

      if (handles.set(id, EXITED, exit !== null)) epoch += 1;
    }

    return epoch;
  });

  const exited = (id: string): boolean => {
    railFlags();
    handles.claim(id);

    return handles.flag(id, EXITED) || rail.terminalExit(id) !== null;
  };

  const present = (id: string): boolean => {
    railFlags();
    handles.claim(id);

    return handles.flag(id, PRESENT);
  };

  return { exited, present };
};
