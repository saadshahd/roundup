import { createEffect, createMemo, createSignal, onCleanup } from "solid-js";
import type { FileComparison } from "@contracts/agent/FileComparison";
import type { OwnedGroupKey } from "@contracts/agent/OwnedGroupKey";
import type { Spot } from "@contracts/agent/Spot";
import type { Events } from "../app/events";
import { failureOf } from "../app/failureOf";
import type { AppSeam } from "../app/seam";
import { copy } from "./copy";
import type { Spotted } from "./diffDraw";
import type { Grouped } from "./modules";
import { watchTurns } from "./owned";
import { createRetries } from "./retries";
import { placeCounts } from "./repeats";

const NONE: readonly Spot[] = [];

type ToolSpot = Spot & { source: { kind: "tool"; name: string } };

const isTool = (spot: Spot): spot is ToolSpot => spot.source.kind === "tool";

export const sourceLabel = (spot: Spot) => spot.source.kind === "tool" ? spot.source.name : copy.repeats;

export const createSpotted = (spots: () => readonly Spot[] | undefined) => createMemo((): readonly Spotted[] => (spots() ?? []).map(spot => ({ spotting: true as const, side: "new" as const, start: spot.start, end: spot.end, spot })), { equals: (a, b) => a.length === b.length && a.every((each, at) => each.spot === b[at]?.spot && each.start === b[at]?.start && each.end === b[at]?.end) });

const newLines = (read: FileComparison) => read.new.kind === "text" ? read.new.text.replace(/\n$/, "").split("\n").length : 0;

export const undrawn = (spots: readonly Spot[], read: FileComparison | undefined, drawable: boolean) => read === undefined ? NONE : spots.filter(spot => spot.path === read.newPath && (!drawable || spot.end > newLines(read)));

export const sourceCounts = (grouped: Grouped, spots: readonly Spot[]): ReadonlyMap<string, readonly (readonly [string, number])[]> => {
  const tools = spots.filter(isTool);
  const counts = new Map<string, (readonly [string, number])[]>();

  for (const name of new Set(tools.map(spot => spot.source.name))) {
    for (const [item, count] of placeCounts(grouped, tools.filter(spot => spot.source.name === name))) counts.set(item, [...counts.get(item) ?? [], [name, count]]);
  }

  return counts;
};

export const createSpots = (input: { app: AppSeam; events: Events; id: string; on: () => boolean; ready: () => boolean; group: () => OwnedGroupKey | undefined }) => {
  const [answer, setAnswer] = createSignal<readonly Spot[]>();
  let generation = 0;
  let begun = false;
  const retries = createRetries(() => { if (begun) void ask(); });

  const ask = async () => {
    const mine = ++generation;
    const group = input.group();
    let spots: readonly Spot[] = NONE;
    const failure = await failureOf(async () => { spots = (await input.app.rpc("agent.spots", group ? { id: input.id, group } : { id: input.id })).spots; });

    if (mine !== generation) return;
    setAnswer(failure === null ? spots : undefined);

    if (failure === null) retries.fresh(); else retries.failed();
  };

  const begin = () => { retries.fresh(); void ask(); };

  createEffect(() => ({ on: input.on(), ready: input.ready(), group: input.group() }), ({ on, ready }) => {
    if (!on) {
      generation += 1;
      begun = false;
      setAnswer(undefined);
      retries.fresh();
    } else if (ready) {
      begun = true;
      begin();
    }
  });

  onCleanup(watchTurns(input.events, input.id, { wrote: () => undefined, ended: () => { if (begun) begin(); } }));

  return {
    list: (): readonly Spot[] => answer() ?? NONE,
    again: () => { if (begun) begin(); },
  };
};
