import { createEffect, createMemo, createSignal, onCleanup, type Accessor } from "solid-js";
import type { MacLoad } from "@contracts/project/MacLoad";
import type { AppSeam } from "../app/seam";
import type { Events } from "../app/events";
import { appSettings, saveAppSettings, storedSettings } from "../settings/preferences";
import type { createNow } from "./clock";
import type { RailState } from "./rail";
import type { createAgentLoads } from "./agentLoads";

const HOUR_MS = 3_600_000;

const MORNING_HOUR = 6;

const MOST_AGENTS = 3;

const LEAST_CORES = 0.5;

export type Quiet = "clears" | "hour" | "morning";

export type Loader = { project: string; projectName: string; id: string; name: string; cores: number };

type Loaded = { project: { path: string; name: string }; rail: Pick<RailState, "nodes">; loads: ReturnType<typeof createAgentLoads>; macLoad: Accessor<MacLoad | null> };

export type Overload = { times: number; loaders: readonly Loader[] };

export const quietEnd = (quiet: Exclude<Quiet, "clears">, now: number): number => {
  if (quiet === "hour") return now + HOUR_MS;

  const morning = new Date(now);

  morning.setHours(MORNING_HOUR, 0, 0, 0);

  if (morning.getTime() <= now) morning.setDate(morning.getDate() + 1);

  return morning.getTime();
};

export const quiets = (quiet: Quiet, from: number): Promise<string | null> =>
  saveAppSettings({ overloadQuiet: quiet === "clears" ? { kind: "clears" } : { kind: "until", at: quietEnd(quiet, from) } });

export const createMacLoad = (app: AppSeam, events: Events, daemonExit: Accessor<unknown>) => {
  const [read, setRead] = createSignal<MacLoad | null>(null);

  onCleanup(events.subscribe(event => { if (event.name === "mac.loadChanged") setRead(event.data); }));
  void app.rpc("mac.load", null).then(first => setRead(now => now ?? first), () => {});

  return () => daemonExit() ? null : read();
};

export const createOverload = (projects: Accessor<readonly Loaded[]>, now: Pick<ReturnType<typeof createNow>, "subscribe">): Accessor<Overload | null> => {
  const reads = createMemo(() => projects().flatMap(each => each.macLoad() ?? []));
  const over = createMemo(() => reads().find(read => read.overloaded));
  const listed = createMemo(() => projects().some(({ macLoad, loads }) => macLoad()?.overloaded === true && loads.answered()));
  const cleared = () => reads().length > 0 && !over();
  const quiet = () => appSettings().overloadQuiet;
  const clock = now.subscribe(() => over() !== undefined && quiet()?.kind === "until");

  createEffect(() => over() ? projects().map(each => each.loads) : [], loads => { for (const each of loads) each.readOnce(); });
  createEffect(() => cleared() && storedSettings().overloadQuiet?.kind === "clears", ended => { if (ended) void saveAppSettings({ overloadQuiet: null }); });

  const quieted = createMemo(() => {
    const until = quiet();

    return until?.kind === "clears" || until?.kind === "until" && clock() < until.at;
  });

  return createMemo(() => {
    const read = over();

    if (!read || !listed() || quieted()) return null;

    const loaders = projects().flatMap(({ project, rail, loads }) => rail.nodes.flatMap(node => {
      const load = loads.of(node.id);

      return load && load.cores >= LEAST_CORES ? [{ project: project.path, projectName: project.name, id: node.id, name: node.name, cores: load.cores }] : [];
    }));

    return { times: Math.round((read.load ?? 0) / read.cores), loaders: loaders.toSorted((a, b) => b.cores - a.cores).slice(0, MOST_AGENTS) };
  });
};
