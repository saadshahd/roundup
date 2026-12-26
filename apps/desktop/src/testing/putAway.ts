import type { RailNode } from "@contracts/agent/RailNode";
import type { FakeApp } from "./fakeApp";

export const answerPutAway = (app: Pick<FakeApp, "handlers">): void => {
  const keep = (ids: readonly string[], change: Pick<RailNode, "settled" | "later">) => {
    const read = app.handlers["rail.tree"];
    app.handlers["rail.tree"] = async params => ((await read?.(params)) ?? []).map(node => ids.includes(node.id) ? { ...node, ...change } : node);

    return null;
  };

  app.handlers["rail.setSettled"] = ({ ids, settled }) => keep(ids, { settled });
  app.handlers["rail.setLater"] = ({ ids, later }) => keep(ids, { later });
};
