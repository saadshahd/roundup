import { createMemo } from "solid-js";
import type { ConnectedProject } from "../state/connectedProject";
import { shownTerminalId } from "../state/doorNode";
import { createHandles, EXITED, PRESENT, type Handles, type IndexMap, type Layout } from "./handles";

type Rail = ConnectedProject["rail"];

const exitOf = (rail: Rail, at: number | undefined, id: string): boolean => {
  if (at === undefined) return rail.terminalExit(id) !== null;

  const node = rail.topology().nodes[at];

  return node !== undefined && rail.exitOf(node) !== null;
};

export const createRailHandles = (rail: Rail) => {
  const layout = createMemo((): Layout => {
    const { nodes } = rail.topology();

    const anchors = new Map(nodes.flatMap((node, at): [string, number][] => {
      const id = shownTerminalId(node);

      return id === null ? [] : [[id, at]];
    }));

    return { anchors, base: nodes.length };
  });

  const listed = createMemo(() => new Set(rail.terminals().map((terminal) => terminal.id)));

  const handles: Handles = createHandles(layout, (id) => {
    const at = layout().anchors.get(id);

    handles.set(id, PRESENT, at !== undefined || listed().has(id));
    handles.set(id, EXITED, exitOf(rail, at, id));
  });

  return { handles, layout, listed };
};

export const createRailFlags = (rail: Rail, { handles, layout, listed }: ReturnType<typeof createRailHandles>, holders: IndexMap<unknown>) => {
  let epoch = 0;

  const railFlags = createMemo(() => {
    const { anchors } = layout(), here = listed();

    rail.exitedIds();
    handles.rebase();

    for (const id of handles.ids()) {
      const at = anchors.get(id), present = at !== undefined || here.has(id);

      if (handles.flag(id, PRESENT) && !present && !holders.has(id)) { handles.drop(id); epoch += 1; continue; }

      if (handles.set(id, PRESENT, present)) epoch += 1;

      if (handles.set(id, EXITED, exitOf(rail, at, id))) epoch += 1;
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
