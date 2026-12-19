import type { RailNode } from "@contracts/agent/RailNode";
import { knockerOf } from "./knock";
import { isDoor } from "./doorNode";

type Workstream = Extract<RailNode, { kind: "workstream" }>;

const knocks = (node: Workstream) => knockerOf(node) !== null;

const applyStatus = (shown: Workstream, row: Workstream) => {
  if (knocks(shown) || knocks(row)) shown.status = row.status && { ...row.status };
  else if (shown.status && (row.status?.label === "stalled") !== (shown.status.label === "stalled")) shown.status.label = row.status?.label ?? "";
};

const applyRow = (shown: RailNode, row: RailNode) => {
  if (!isDoor(shown) || !isDoor(row)) {
    const { name: _name, parent: _parent, order: _order, ...derived } = row;

    Object.assign(shown, derived);

    return;
  }

  delete shown.unreachable;

  if (row.unreachable !== undefined) shown.unreachable = row.unreachable;

  if (shown.kind !== "workstream" || row.kind !== "workstream") return;

  delete shown.workstream_state;
  delete shown.waiting;

  if (row.workstream_state !== undefined) shown.workstream_state = row.workstream_state;

  if (row.waiting !== undefined) shown.waiting = row.waiting;

  applyStatus(shown, row);
};

/** RT8881b: the rows a `rail.nodesChanged` carries replace their derived values; a Door's status comes by its own events, and an unconfirmed rename or move stands until the Daemon answers it. */
export const applyDerived = (tree: RailNode[], rows: RailNode[]) => {
  for (const row of rows) {
    const shown = tree.find(node => node.id === row.id);

    if (shown) applyRow(shown, row);
  }
};
