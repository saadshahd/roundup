import PQueue from "p-queue";
import { createEffect, createMemo, createSignal, onCleanup, untrack } from "solid-js";
import type { ScanSpots } from "@contracts/agent/ScanSpots";
import type { Spot } from "@contracts/agent/Spot";
import type { Events } from "../app/events";
import { failureOf } from "../app/failureOf";
import type { AppSeam } from "../app/seam";
import { createLate } from "./late";
import type { Grouped } from "./modules";
import { reachKey, watchTurns, type Reach } from "./owned";
import { createRetries } from "./retries";

const NONE: readonly Spot[] = [];

const afterPaint = () => new Promise<void>(resolve => requestAnimationFrame(() => setTimeout(resolve)));

export type Span = { path: string; start: number; end: number };

export const placeCounts = (grouped: Grouped, spans: readonly Span[]): ReadonlyMap<string, number> => {
  const spansAt = new Map<string, number>();

  for (const span of spans) spansAt.set(span.path, (spansAt.get(span.path) ?? 0) + 1);

  return new Map(grouped.modules.flatMap(item => {
    const count = [...new Set(item.files.map(file => file.path))].reduce((sum, path) => sum + (spansAt.get(path) ?? 0), 0);

    return count > 0 ? [[item.name, count] as const] : [];
  }));
};

export const createRepeatScan = (input: { app: AppSeam; events: Events; id: string; on: () => Reach | null; ready: () => boolean }) => {
  const [answer, setAnswer] = createSignal<ScanSpots>();
  const [running, setRunning] = createSignal(false);
  const late = createLate(running);
  let generation = 0;
  let wrote = false;
  let begun = false;
  const queue = new PQueue({ concurrency: 1 });
  const retries = createRetries(() => { if (begun) run(); });

  type Reply = { spots?: ScanSpots };

  const scan = async () => {
    const mine = generation;
    const reply: Reply = {};

    setRunning(true);
    await afterPaint();

    const at = untrack(input.on);

    if (!at) return void setRunning(false);

    const failure = await failureOf(async () => { reply.spots = await input.app.rpc("agent.repeatScan", { id: input.id, ...at }); });

    if (mine === generation) {
      setAnswer(failure === null ? reply.spots : undefined);

      if (failure === null) retries.fresh(); else retries.failed();
    }

    setRunning(queue.size > 0);
  };

  const run = () => { if (queue.size === 0) void queue.add(scan); };

  createEffect(() => ({ on: reachKey(input.on()), ready: input.ready() }), ({ on, ready }) => {
    if (!on) {
      generation += 1;
      begun = false;
      queue.clear();
      setAnswer(undefined);
      retries.fresh();
      setRunning(false);
    } else if (ready && !begun) {
      begun = true;
      retries.fresh();
      run();
    }
  });

  onCleanup(watchTurns(input.events, input.id, {
    wrote: () => { wrote = true; },
    ended: () => {
      if (wrote && begun) {
        retries.fresh();
        run();
      }

      wrote = false;
    },
  }));

  return {
    spots: (): readonly Spot[] => answer()?.spots ?? NONE,
    scanning: () => running() && late(),
    partial: () => answer()?.complete === false,
    again: () => { if (begun) { retries.fresh(); run(); } },
  };
};

export type RepeatScan = ReturnType<typeof createRepeatScan>;
