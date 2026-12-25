import { percentile } from "./keystrokes";

export const SURFACES = ["pad", "todo", "changes"] as const;

export type Surface = (typeof SURFACES)[number];

export const START_TARGETS = { firstRailRowMs: 300, clickToLayoutP95Ms: 16 } as const;

export const SLOWER = 1.1;

export const SAME_COMMIT_HIGHEST = 1.0723;

const REPEAT_LOADS = 20;

export type StartReadings = { firstRailRowMs: number[]; clickToLayoutMs: Record<Surface, number[]> };

export type StartPair = { base: StartReadings; head: StartReadings };

export type Stage = "firstRailRow" | Surface;

export type StageReport = { n: number; baseMedian: number | null; headMedian: number | null; ratio: number | null; headP95: number | null; baseP95: number | null };

export type StartReport = {
  exit: 0 | 1 | 2;
  stages: Record<Stage, StageReport>;
  diagnostic: string[];
  overTarget: string[];
  unconfirmed: Stage[];
  repeated: { stage: Stage; first: number; repeat: number }[];
};

export type Repeats = Partial<Record<Stage, StartPair>>;

export const repeatStart = async (stages: readonly Stage[], measure: (loads: number, stages: readonly Stage[]) => Promise<StartPair>): Promise<Repeats> => {
  if (stages.length === 0) return {};

  const pair = await measure(REPEAT_LOADS, stages);

  return Object.fromEntries(stages.map(stage => [stage, pair]));
};

const sorted = (values: number[]) => [...values].sort((a, b) => a - b);

const read = (values: number[], at: number) => (values.length === 0 ? null : percentile(sorted(values), at));

const reading = (pair: StartPair, name: Stage, at: number) => {
  const side = (readings: StartReadings) => read(name === "firstRailRow" ? readings.firstRailRowMs : readings.clickToLayoutMs[name], at);
  const b = side(pair.base);
  const h = side(pair.head);

  return b === null || h === null ? null : h / b;
};

export const judgeStart = ({ base, head }: StartPair, repeats: Repeats = {}): StartReport => {
  const unconfirmed: Stage[] = [];
  const repeated: StartReport["repeated"] = [];
  const diagnostic: string[] = [];
  const overTarget: string[] = [];
  let over = false;

  const stage = (name: Stage, baseValues: number[], headValues: number[], target: { at: number; ms: number }): StageReport => {
    const b = read(baseValues, 0.5);
    const h = read(headValues, 0.5);
    const bp = read(baseValues, 0.95);
    const hp = read(headValues, 0.95);

    if (b === null || h === null || bp === null || hp === null) { diagnostic.push(`unmeasured: ${name}`);

 return { n: headValues.length, baseMedian: b, headMedian: h, ratio: null, headP95: hp, baseP95: bp }; }

    const [baseReading, headReading] = target.at === 0.5 ? [b, h] : [bp, hp];
    const label = target.at === 0.5 ? "median" : "p95";
    const ratio = headReading / baseReading;

    if (ratio > SLOWER) {
      diagnostic.push(`${name} ${label} ${headReading.toFixed(1)} ms is ${ratio.toFixed(2)} times the merge-base's ${baseReading.toFixed(1)} ms, over ${SLOWER}`);

      const again = repeats[name];
      const second = again ? reading(again, name, target.at) : null;

      if (second === null) { over = true; unconfirmed.push(name); } else {
        repeated.push({ stage: name, first: ratio, repeat: second });

        if (second > SLOWER) { over = true; diagnostic.push(`${name} repeat with fresh starts is ${second.toFixed(2)} times, over ${SLOWER}`); }
      }
    }

    if (headReading > target.ms) overTarget.push(`${name} ${label} ${headReading.toFixed(1)} ms, target ${target.ms} ms`);

    return { n: headValues.length, baseMedian: b, headMedian: h, ratio, headP95: hp, baseP95: bp };
  };

  const rail = { at: 0.5, ms: START_TARGETS.firstRailRowMs };
  const open = { at: 0.95, ms: START_TARGETS.clickToLayoutP95Ms };

  const stages = {
    firstRailRow: stage("firstRailRow", base.firstRailRowMs, head.firstRailRowMs, rail),
    pad: stage("pad", base.clickToLayoutMs.pad, head.clickToLayoutMs.pad, open),
    todo: stage("todo", base.clickToLayoutMs.todo, head.clickToLayoutMs.todo, open),
    changes: stage("changes", base.clickToLayoutMs.changes, head.clickToLayoutMs.changes, open),
  };

  const unmeasured = diagnostic.some(line => line.startsWith("unmeasured"));

  return { exit: unmeasured ? 2 : over ? 1 : 0, stages, diagnostic, overTarget, unconfirmed, repeated };
};
