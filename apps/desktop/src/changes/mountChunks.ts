import { createEffect, createSignal } from "solid-js";
import type { Grouped } from "./modules";

const FIRST = 40;

const STEP = 80;

export const createChunked = (total: () => number) => {
  const [count, setCount] = createSignal(FIRST);

  createEffect(() => [count(), total()] as const, ([done, all]) => {
    if (done >= all) return;

    const id = setTimeout(() => setCount(done + STEP));

    return () => clearTimeout(id);
  });

  return count;
};

export const rowCount = (grouped: Grouped) => grouped.modules.reduce((sum, module) => sum + 1 + module.files.length, 0) + grouped.noise.reduce((sum, noise) => sum + 1 + noise.files.length, 0);

export const firstRows = (grouped: Grouped, rows: number, kept: string | undefined): Grouped => {
  let left = rows;

  const take = <T extends { files: unknown[] }>(each: T, kept: boolean): T | undefined => {
    if (left <= 0 && !kept) return undefined;

    const files = each.files.slice(0, Math.max(0, left - 1));

    left -= 1 + files.length;

    return { ...each, files };
  };

  return {
    modules: grouped.modules.flatMap(module => take(module, kept === `m:${module.name}`) ?? []),
    noise: grouped.noise.flatMap(noise => take(noise, false) ?? []),
  };
};
