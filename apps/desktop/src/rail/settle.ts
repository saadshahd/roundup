import type { AppSeam } from "../app/seam";
import type { RailNode } from "@contracts/agent/RailNode";
import type { RailState } from "../state/rail";
import { hasConversation, isDoor } from "../state/doorNode";
import { descendantsOf, isMode, isWorkstream, type RailSource } from "../state/railTopology";
import type { MenuEntry } from "../ui/contextMenu";
import { markDoneOf } from "./attention";
import { copy } from "./copy";
import { setLater, underLater } from "./later";
import { railCommand } from "./railCommands";
import type { RowHistory } from "./rowHistory";

type Settling = Pick<RailState, "draw" | "refresh" | "commandFailure" | "topology" | "collapsed" | "dismissed" | "dismiss">;

const working = (node: RailNode): boolean => isDoor(node) && node.status?.kind === "working";

export const canPutAway = (source: RailSource, node: RailNode): boolean =>
  (isWorkstream(node) ? hasConversation(node) : node.kind === "agent" && !isMode(node)) && ![node, ...descendantsOf(source, node.id)].some(working);

const underSettled = (rail: Pick<RailState, "topology">, node: RailNode): boolean => {
  const tree = rail.topology();

  return node.parent !== null && tree.nodes[tree.index.get(node.parent) ?? -1]?.settled === true;
};

const setSettled = async (app: Pick<AppSeam, "rpc">, rail: Pick<RailState, "draw" | "refresh" | "commandFailure">, ids: readonly string[], settled: boolean): Promise<boolean> =>
  (await railCommand(rail, {
    item: ids[0] ?? "",
    draw: () => rail.draw(tree => tree.map(node => ids.includes(node.id) ? { ...node, settled } : node)),
    call: () => app.rpc("rail.setSettled", { ids: [...ids], settled }),
  })).kind === "applied";

export const foldAt = (rail: Pick<RailState, "topology">, node: RailNode): string => {
  const tree = rail.topology();

  return `settled:${node.parent ?? tree.section[tree.index.get(node.id) ?? -1]}`;
};

export const settleOf = (app: Pick<AppSeam, "rpc">, rail: Settling, history: RowHistory, nodes: readonly RailNode[]) => {
  const away = () => nodes.filter(node => node.settled !== true && node.later !== true && canPutAway(rail.topology(), node));

  const marks = () => nodes.flatMap(node => {
    const mark = markDoneOf(rail, node);

    return mark.offered() ? [mark] : [];
  });

  const run = async () => {
    const put = away();
    const ids = put.map(node => node.id);
    const [first] = put;

    if (!first) {
      for (const mark of marks()) mark.run();

      return;
    }

    history.lately({ at: foldAt(rail, first), ids });

    if (await setSettled(app, rail, ids, true)) history.record(copy.undoSettle(first.name), () => setSettled(app, rail, ids, false), () => setSettled(app, rail, ids, true));
  };

  return { offered: () => away().length > 0 || marks().length > 0, run };
};

const bringBack = async (app: Pick<AppSeam, "rpc">, rail: Settling, history: RowHistory, nodes: readonly RailNode[]) => {
  const later = nodes.filter(node => node.later === true);
  const settled = nodes.flatMap(node => node.settled === true ? [node.id] : []);

  const set = async (away: boolean) => {
    const moved = await Promise.all(later.map(node => setLater(app, rail, [node.id], away, node.later_until ?? null)));

    return moved.every(Boolean) && (settled.length === 0 || await setSettled(app, rail, settled, away));
  };

  if (await set(false)) history.record(copy.undoBringBack(nodes[0]?.name ?? ""), () => set(true), () => set(false));
};

export const settleEntries = (app: Pick<AppSeam, "rpc">, rail: Settling, history: RowHistory, nodes: readonly RailNode[]): MenuEntry[] => {
  if (nodes.every(node => node.later === true || node.settled === true)) return nodes.some(node => underLater(rail, node) || underSettled(rail, node)) ? [] : [{ id: "bring-back", label: copy.bringBack, run: () => bringBack(app, rail, history, nodes.map(node => ({ ...node }))) }];
  const settle = settleOf(app, rail, history, nodes);

  return settle.offered() ? [{ id: "settle", label: nodes.length > 1 ? copy.settleAll : copy.settle, ...nodes.length === 1 && { shortcut: "S" }, run: settle.run }] : [];
};
