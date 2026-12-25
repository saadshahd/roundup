import type { AppSeam } from "../app/seam";
import type { RailNode } from "@contracts/agent/RailNode";
import type { RailState } from "../state/rail";
import type { MenuEntry } from "../ui/contextMenu";
import type { RowHistory } from "./rowHistory";
import { copy } from "./copy";
import { railCommand } from "./railCommands";

type Drawn = Pick<RailState, "draw" | "refresh" | "commandFailure">;

const HOUR_MS = 3_600_000;

const MORNING = 9;

const MONDAY = 1;

export const canLater = (node: RailNode): boolean => node.kind === "agent" || (node.parent === null && node.kind !== "extension");

export const setLater = async (app: Pick<AppSeam, "rpc">, rail: Drawn, ids: readonly string[], later: boolean, until: number | null = null): Promise<boolean> =>
  (await railCommand(rail, {
    item: ids[0] ?? "",
    draw: () => rail.draw(tree => tree.map(node => ids.includes(node.id) ? { ...node, later, later_until: later ? until : null, ...later && { settled: false } } : node)),
    call: () => app.rpc("rail.setLater", { ids: [...ids], later, until }),
  })).kind === "applied";

export const setSettled = async (app: Pick<AppSeam, "rpc">, rail: Pick<RailState, "draw" | "refresh" | "commandFailure">, ids: readonly string[], settled: boolean): Promise<boolean> =>
  (await railCommand(rail, {
    item: ids[0] ?? "",
    draw: () => rail.draw(tree => tree.map(node => ids.includes(node.id) ? { ...node, settled } : node)),
    call: () => app.rpc("rail.setSettled", { ids: [...ids], settled }),
  })).kind === "applied";

const morningIn = (now: number, days: number): number => {
  const at = new Date(now);

  return new Date(at.getFullYear(), at.getMonth(), at.getDate() + days, MORNING).getTime();
};

export const snoozeTimes = (now: number): { id: string; label: string; until: number | null }[] => {
  const toMonday = (MONDAY - new Date(now).getDay() + 7) % 7 || 7;

  return [
    { id: "hour", label: copy.snoozeHour, until: now + HOUR_MS },
    { id: "tomorrow", label: copy.snoozeTomorrow, until: morningIn(now, 1) },
    ...(toMonday === 1 ? [] : [{ id: "monday", label: copy.snoozeMonday, until: morningIn(now, toMonday) }]),
    { id: "open", label: copy.snoozeOpen, until: null },
  ];
};

const DAY_MS = 86_400_000;

export const returnTime = (until: number, now: number): string => {
  const at = new Date(until);
  const clock = at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });

  if (at.toDateString() === new Date(now).toDateString()) return clock;

  return `${at.toLocaleDateString([], until - now < 6 * DAY_MS ? { weekday: "short" } : { day: "numeric", month: "short" })} ${clock}`;
};

export const underLater = (rail: Pick<RailState, "topology">, node: RailNode): boolean => {
  const tree = rail.topology();

  return node.parent !== null && tree.deferred[tree.index.get(node.parent) ?? -1] === true;
};

export const snoozable = (rail: Pick<RailState, "topology">, nodes: readonly RailNode[]): boolean => nodes.every(node => canLater(node) && !underLater(rail, node));

export const snooze = async (app: Pick<AppSeam, "rpc">, rail: Drawn, history: RowHistory, nodes: readonly RailNode[], until: number | null) => {
  const before = nodes.map(node => ({ id: node.id, name: node.name, later: node.later === true, until: node.later_until ?? null, settled: node.settled === true }));
  const ids = before.map(node => node.id);
  const go = () => setLater(app, rail, ids, true, until);

  // Snoozing clears `settled`, so undoing has to settle a row from the fold again.
  const back = async () => {
    const restored = await Promise.all(before.map(node => setLater(app, rail, [node.id], node.later, node.until)));
    const settled = before.flatMap(node => node.settled ? [node.id] : []);

    return restored.every(Boolean) && (settled.length === 0 || await setSettled(app, rail, settled, true));
  };

  history.lately({ at: "later", ids });

  if (await go()) history.record(copy.undoSnooze(before[0]?.name ?? ""), back, go);
};

export const snoozeEntry = (rail: Pick<RailState, "topology">, nodes: readonly RailNode[], now: number, put: (until: number | null) => void): MenuEntry[] => !snoozable(rail, nodes) ? [] : [{
  id: "snooze", label: copy.snooze,
  children: snoozeTimes(now).map(time => ({ id: `snooze:${time.id}`, label: time.label, group: time.until === null ? "1" : "0", run: () => put(time.until) })),
}];
