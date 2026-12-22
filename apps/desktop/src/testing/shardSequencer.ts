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

// A shard's test files run side by side on a 4-vCPU runner: a shard takes about its longest file, or its summed file time
// over this many files at once, whichever is longer. In 24 shards, a shard of mostly App files ran two at once
// (runs 43978648036 and 43980573815): beside Chromium, each took up to half again its measured time.
const PARALLEL_FILES = 2;

// A file's environment and imports cost this much besides the duration vitest prints for it: on `main`, they took 36%
// of the time of a shard holding 117 files, about two seconds a file.
const FILE_SETUP_SECONDS = 2;

// The serial project's files run alone after the parallel ones. Fitted on the 84 shard test steps of runs 46222528693,
// 46226723587 and 46234439377 against durations averaged over those runs and two earlier ones, a shard's step grew 1.68 s for
// each serial second and 0.66 s for each parallel second (0.66 = 1.32 / PARALLEL_FILES), so a serial second weighs this much
// against a parallel one.
const SERIAL_WEIGHT = 1.3;

// A file named `*_webkit.test.*` needs Playwright's WebKit, which only the first shard installs (check.yml).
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

/** A file longer than a fair share keeps a shard nearly to itself. Every shard computes the same answer from the same file list, so the shards partition it. */
export function assignShards(files: readonly string[], measured: Seconds, count: number, serial: ReadonlySet<string> = new Set()): string[][] {
  return place(files, measured, count, serial).map((shard) => shard.files);
}

/** A budget below the slowest file's own time rises to it, since no count ends that file sooner. */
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

  for (const file of longestFirst(files, measured)) {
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

// Run 41053555900 timed out: heavy files run serially after App work (vite.config.ts), not in its parallel pool.
export const serialFiles = (specs: readonly TestSpecification[], root: string): Set<string> =>
  new Set(specs.flatMap((spec) => spec.project.config.maxWorkers === 1 ? relative(root, spec.moduleId) : []));

/** Balances shards by the durations measured on `main` (`just web-durations`). */
export default class TimedSequencer extends BaseSequencer {
  override async shard(specs: TestSpecification[]): Promise<TestSpecification[]> {
    const { root, shard } = this.ctx.config;

    if (!shard) return specs;
    const byFile = new Map(specs.map((spec) => [relative(root, spec.moduleId), spec]));
    const serial = serialFiles(specs, root);
    const mine = assignShards([...byFile.keys()], durations, shard.count, serial)[shard.index - 1] ?? [];

    return mine.flatMap((file) => byFile.get(file) ?? []);
  }

  // Vitest sorts after it shards, by file size when it has no earlier run to read: a browser test is a small file that
  // runs for minutes, so left to that order it starts last and the shard waits on its tail. Start the longest first.
  override async sort(specs: TestSpecification[]): Promise<TestSpecification[]> {
    const { root } = this.ctx.config;
    const byFile = new Map(specs.map((spec) => [relative(root, spec.moduleId), spec]));

    return longestFirst([...byFile.keys()], durations).flatMap((file) => byFile.get(file) ?? []);
  }
}