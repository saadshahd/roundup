import { flush, Show } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";

import { ancestorsOf, type RailTopology } from "../state/railTopology";
import { afterElseBefore } from "../keys/survivor";
import type { AppSeam } from "../app/seam";
import type { ConnectedProject } from "../state/connectedProject";
import type { RailState } from "../state/rail";
import { CHORDS } from "../keys/chords";
import { copyEntries } from "./copyEntries";
import { snooze, snoozeEntry } from "./later";
import { createRegenerate } from "./regenerate";
import { createRowHistory } from "./rowHistory";
import type { createNotes } from "./notes";
import { keyedRowIdAt, rowIdAt } from "./rows";
import { registerKeys } from "../keys/registry";
import { settleEntries, settleOf } from "./settle";
import { UndoLately } from "./UndoLately";

type Rows = {
  app: AppSeam;
  rail: RailState;
  drafts: Pick<ConnectedProject["drafts"]["undo"], "recordRow" | "undo">;
  chosen: (node: RailNode) => readonly RailNode[];
  gone: () => boolean;
  focused: () => string | null;
  focus: (id: string) => void;
  nodeIds: () => readonly string[];
  topology: () => RailTopology;
  notes: Pick<ReturnType<typeof createNotes>, "tell" | "hold">;
};

export const createPutAway = ({ app, rail, drafts, chosen, gone, focused, focus, nodeIds, topology, notes }: Rows) => {
  const history = createRowHistory(drafts);
  const regenerate = createRegenerate(app, rail, notes, history);

  const focusAfterLeave = (nodes: readonly RailNode[]) => {
    const ids = new Set(nodes.map(node => node.id));
    const initialRow = focused();
    const next = initialRow !== null && ids.has(initialRow) ? afterElseBefore(nodeIds(), initialRow, id => !ids.has(id) && !ancestorsOf(topology(), id).some(each => ids.has(each))) : undefined;

    return () => {
      flush();

      if (next !== undefined && initialRow !== null && !nodeIds().includes(initialRow)) requestAnimationFrame(() => focus(next));
    };
  };

  const settleRows = (nodes: readonly RailNode[]) => {
    const land = focusAfterLeave(nodes);

    void settleOf(app, rail, history, nodes).run();
    land();
  };

  const snoozeAt = (nodes: readonly RailNode[]) => (until: number | null) => {
    const land = focusAfterLeave(nodes);

    void snooze(app, rail, history, nodes, until);
    land();
  };

  const snoozeRows = (nodes: readonly RailNode[]) => snoozeEntry(rail, nodes, Date.now(), snoozeAt(nodes));

  const settles = (id: string | null | undefined) => rail.nodes.find(node => node.id === id && settleOf(app, rail, history, [node]).offered());

  const undoLatest = () => {
    const ids = history.latest()?.ids ?? [];

    void drafts.undo("rail").then(() => {
      flush();

      if (ids[0] !== undefined) focus(ids[0]);
    });
  };

  const undoAt = (at: string) => history.latest()?.at === at;

  const undoLately = (at: string) => <Show when={undoAt(at)}><UndoLately undo={undoLatest} /></Show>;

  const rowEntries = (node: RailNode, connected: Parameters<typeof copyEntries>[0], copyNotes: Parameters<typeof copyEntries>[2]) => [
    ...settleEntries(app, rail, history, [node]).map(entry => entry.id === "settle" ? { ...entry, run: () => settleRows([node]) } : entry),
    ...snoozeRows([node]),
    ...regenerate(node),
    ...copyEntries(connected, node, copyNotes),
  ];

  const selectionEntries = (chosen: readonly RailNode[]) => [...settleEntries(app, rail, history, chosen), ...snoozeRows(chosen)];

  registerKeys({ kind: "app" }, [{
    action: CHORDS["rail.settle"], when: press => settles(keyedRowIdAt(press, rail.selected())) !== undefined, capture: focus => {
      const id = rowIdAt(focus, rail.selected());

      return { available: () => !!focus?.isConnected && !gone() && settles(id) !== undefined, invoke: () => {
        const node = settles(id);

        if (node) settleRows(chosen(node));
      } };
    },
  }]);

  return { settleRows, rowEntries, selectionEntries, undoAt, undoLately };
};
