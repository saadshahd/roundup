import { createEffect, createSignal } from "solid-js";
import { groupKey, type Grouped } from "./modules";

const FIRST = 40;

const STEP = 320;

export const createChunked = (total: () => number, ready: () => boolean) => {
  const [count, setCount] = createSignal(FIRST);

  createEffect(() => [count(), total(), ready()] as const, ([done, all, on]) => {
    if (!on || done >= all) return;

    const id = setTimeout(() => setCount(done + STEP));

    return () => clearTimeout(id);
  });

  return count;
};

export const rowCount = (grouped: Grouped) => grouped.reduce((sum, group) => sum + 1 + group.files.length, 0);

export const firstRows = (grouped: Grouped, rows: number, kept: string | undefined): Grouped => {
  let left = rows;

  const take = <T extends { files: unknown[] }>(each: T, kept: boolean): T | undefined => {
    if (left <= 0 && !kept) return undefined;

    const files = each.files.slice(0, Math.max(0, left - 1));

    left -= 1 + files.length;

    return { ...each, files };
  };

  return grouped.flatMap(group => take(group, kept === groupKey(group)) ?? []);
};
