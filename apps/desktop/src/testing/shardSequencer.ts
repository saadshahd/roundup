import { relative } from "node:path";
import { BaseSequencer } from "vitest/node";
import type { TestSpecification } from "vitest/node";
import measuredDurations from "./shardDurations.json" with { type: "json" };

type Seconds = Readonly<Record<string, number>>;

interface Shard {
  weights: number[];
  serial: number[];
  files: string[];
}

const PARALLEL_FILES = 2;

const FILE_SETUP_SECONDS = 2;

const SERIAL_WEIGHT = 1.3;

export const isWebkitFile = (file: string): boolean => /_webkit\.test\.[jt]sx?$/.test(file);

const durations: Seconds = measuredDurations;

const median = (values: readonly number[]): number => {
  const sorted = [...values].sort((a, b) => a - b);

  return sorted[Math.floor(sorted.length / 2)] ?? 1;
};

export const shardTime = (kept: readonly number[], serial: readonly number[] = []): number => Math.max(0, ...kept, kept.reduce((sum, seconds) => sum + seconds + FILE_SETUP_SECONDS, 0) / PARALLEL_FILES) + SERIAL_WEIGHT * serial.reduce((sum, seconds) => sum + seconds + FILE_SETUP_SECONDS, 0);

const weigh = (measured: Seconds) => {
  const fallback = median(Object.values(measured));

  return (file: string): number => measured[file] ?? fallback;
};

export function longestFirst(files: readonly string[], measured: Seconds): string[] {
  const weight = weigh(measured);

  return [...files].sort((a, b) => weight(b) - weight(a) || (a < b ? -1 : 1));
}

export function assignShards(files: readonly string[], measured: Seconds, count: number, serial: ReadonlySet<string> = new Set()): string[][] {
  return place(files, measured, count, serial).map((shard) => shard.files);
}

export function shardCount(files: readonly string[], measured: Seconds, budget: number, max: number, serial: ReadonlySet<string> = new Set()): number {
  const weight = weigh(measured);
  const limit = Math.max(budget, ...files.map((file) => serial.has(file) ? shardTime([], [weight(file)]) : shardTime([weight(file)])));

  for (let count = 1; count < max; count++) {
    if (place(files, measured, count, serial).every((shard) => shardTime(shard.weights, shard.serial) <= limit)) return count;
  }

  return max;
}

function place(files: readonly string[], measured: Seconds, count: number, serial: ReadonlySet<string>): Shard[] {
  const weight = weigh(measured);
  const shards = Array.from({ length: count }, (): Shard => ({ weights: [], serial: [], files: [] }));

  const pinnedFirst = longestFirst(files, measured).sort((a, b) => Number(isWebkitFile(b)) - Number(isWebkitFile(a)));

  for (const file of pinnedFirst) {
    const finishes = (shard: Shard) => serial.has(file)
      ? shardTime(shard.weights, [...shard.serial, weight(file)])
      : shardTime([...shard.weights, weight(file)], shard.serial);

    const soonest = (isWebkitFile(file) && shards[0]) || shards.reduce((best, shard) => {
      const gap = finishes(shard) - finishes(best);

      return gap < 0 || (gap === 0 && shard.files.length < best.files.length) ? shard : best;
    });

    (serial.has(file) ? soonest.serial : soonest.weights).push(weight(file));
    soonest.files.push(file);
  }

  return shards;
}

export const serialFiles = (specs: readonly TestSpecification[], root: string): Set<string> =>
  new Set(specs.flatMap((spec) => spec.project.config.maxWorkers === 1 ? relative(root, spec.moduleId) : []));

export default class TimedSequencer extends BaseSequencer {
  override async shard(specs: TestSpecification[]): Promise<TestSpecification[]> {
    const { root, shard } = this.ctx.config;

    if (!shard) return specs;
    const byFile = new Map(specs.map((spec) => [relative(root, spec.moduleId), spec]));
    const serial = serialFiles(specs, root);
    const mine = assignShards([...byFile.keys()], durations, shard.count, serial)[shard.index - 1] ?? [];

    return mine.flatMap((file) => byFile.get(file) ?? []);
  }

  override async sort(specs: TestSpecification[]): Promise<TestSpecification[]> {
    const { root } = this.ctx.config;
    const byFile = new Map(specs.map((spec) => [relative(root, spec.moduleId), spec]));

    return longestFirst([...byFile.keys()], durations).flatMap((file) => byFile.get(file) ?? []);
  }
}