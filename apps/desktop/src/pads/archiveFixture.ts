import type { ArchivedPad } from "@contracts/pad/ArchivedPad";
import type { Pad } from "@contracts/pad/Pad";
import { RpcError } from "../app/seam";
import { AGENT, openShelf, padOf } from "./padsFixture";

export const found = <T,>(value: T | null | undefined): T => {
  if (value === null || value === undefined) throw new Error("not rendered");

  return value;
};

export const archivedOf = (name: string, over: Partial<ArchivedPad> = {}): ArchivedPad => ({
  project: "p", operation: `op-${name}`, incarnation: `archived-${name}`, name, updated_at: 0, home: null, home_name: null, ...over,
});

export const openArchive = async (pads: Pad[], archived: ArchivedPad[], options: { archivedFails?: boolean } = {}) => {
  let list = [...archived];
  const restored: string[] = [];
  let refuse: RpcError | null = null;
  let archivedFails = options.archivedFails === true;

  const shelf = await openShelf(pads, false, false, "/p", { search: false, wrap: app => {
    app.handlers["pad.archived"] = () => {
      if (archivedFails) throw new RpcError(-32603, "archived failed");

      return [...list];
    };
  } });

  const { app, state } = shelf;
  const original = found(app.handlers["pad.delete"]);

  app.handlers["pad.restore"] = ({ operation }) => {
    restored.push(operation);

    if (refuse) throw refuse;
    const entry = list.find(one => one.operation === operation);

    if (!entry) throw new RpcError(-32002, "not archived");
    list = list.filter(one => one !== entry);
    const pad: Pad = { ...padOf(entry.name, AGENT), incarnation: entry.incarnation, home: entry.home };
    state.pads = [...state.pads, pad];
    app.emit({ actor: AGENT, name: "pad.changed", data: { name: entry.name } });

    return { project: entry.project, operation, pad, restored: true };
  };

  app.handlers["pad.delete"] = async params => {
    const receipt = await original(params);

    list = [archivedOf(receipt.pad.name, { operation: receipt.operation, incarnation: receipt.pad.incarnation, home: receipt.pad.home }), ...list];

    return receipt;
  };

  return {
    ...shelf, restored,
    refuseWith: (error: RpcError | null) => { refuse = error; },
    failArchived: (on: boolean) => { archivedFails = on; },
  };
};
