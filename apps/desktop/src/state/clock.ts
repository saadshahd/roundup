import { createContext, createEffect, createMemo, createSignal, createStore, useContext, type Accessor } from "solid-js";

export type Clock = () => number;

export const NOW_TICK_MS = 15_000;

type Subscribe = (active: Accessor<boolean>, seconds?: boolean) => Accessor<number>;

export const DisplayClockContext = createContext<Subscribe>(() => () => Date.now());

export const useDisplayNow = (active: Accessor<boolean>, seconds = false): Accessor<number> => useContext(DisplayClockContext)(active, seconds);

export const createNow = (clock: Clock, isLive: Accessor<boolean> = () => true, visible: Accessor<boolean> = () => true): Accessor<number> & { subscribe: Subscribe } => {
  const [now, setNow] = createSignal(clock());
  const [demands, setDemands] = createSignal(0);
  // Its own signal: the Worktree cadence follows `now`, and a 1 s read must not speed it up.
  const [fine, setFine] = createSignal(clock());
  const [fineDemand, setFineDemand] = createStore({ count: 0 });
  createEffect(createMemo(() => visible() && (isLive() || demands() > 0)), (live) => {
    if (!live) return;

    setNow(clock());
    const timer = setInterval(() => setNow(clock()), NOW_TICK_MS);

    return () => clearInterval(timer);
  });

  createEffect(createMemo(() => visible() && fineDemand.count > 0), (live) => {
    if (!live) return;

    setFine(clock());
    const timer = setInterval(() => setFine(clock()), 1000);

    return () => clearInterval(timer);
  });

  const subscribe: Subscribe = (active, seconds = false) => {
    createEffect(active, (live) => {
      if (!live) return;

      if (seconds) {
        setFineDemand((demand) => { demand.count += 1; });

        return () => setFineDemand((demand) => { demand.count -= 1; });
      }

      setDemands((count) => count + 1);

      return () => setDemands((count) => count - 1);
    });

    return seconds ? fine : now;
  };

  return Object.assign(now, { subscribe });
};

export type Elapsed = { unit: "now" | "minutes" | "hours" | "days" | "weeks"; value: number } | { unit: "date"; date: string };

export const elapsed = (updatedAt: number, now: number): Elapsed => {
  const seconds = Math.max(0, now - updatedAt) / 1000;

  if (seconds < 60) return { unit: "now", value: 0 };

  if (seconds < 3600) return { unit: "minutes", value: Math.floor(seconds / 60) };

  if (seconds < 86400) return { unit: "hours", value: Math.floor(seconds / 3600) };

  if (seconds < 604800) return { unit: "days", value: Math.floor(seconds / 86400) };

  if (seconds < 2419200) return { unit: "weeks", value: Math.floor(seconds / 604800) };
  const date = new Date(updatedAt);

  return { unit: "date", date: `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}` };
};
