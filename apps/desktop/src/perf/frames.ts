import type { Fixture } from "./fixture";

/** `docs/motion.md`, Native performance protocol. */
const PROTOCOL = { warmup: 10_000, sample: 60_000, idle: 30_000 };

export type Windows = typeof PROTOCOL;

const STALL_MS = 1000;

const MAX_INTERVAL_MS = 50;

const REFRESH_RATES = [30, 48, 50, 60, 72, 75, 90, 100, 120, 144, 165, 240];

export type Series = {
  n: number;
  p50: number;
  p95: number;
  p99: number;
  max: number;
  long_count: number;
  long_rate: number;
  intervals: number[];
};

type Unmeasured = { status: "unmeasured"; reason: string };

const unmeasured = (stage: string): Unmeasured => ({
  status: "unmeasured",
  reason: `the webview exposes no ${stage} timing to a page; only a native instrument can show it`,
});

/**
 * Event Timing is the one page API paced by presentation, and it cannot stand for the driver's frames: it reports trusted input only, never a
 * synthetic event, and rounds to 8 ms, as coarse as a 120 Hz period.
 */
const presentationReason = (entryTypes: string[]): string =>
  entryTypes.includes("event")
    ? "the webview lists Event Timing, which reports trusted input only and rounds to 8 ms, so it shows neither the driver's frames nor a 120 Hz period; only a native instrument can show presentation"
    : "the webview lists no presentation-paced entry type (no Event Timing); only a native instrument can show presentation";

/** Style, layout and paint recording together, not split and not displayed. */
export type UpdateStage =
  | { status: "measured"; scope: string; n: number; p50: number; p95: number; p99: number; max: number; intervals: number[] }
  | Unmeasured;

const UPDATE_SCOPE = "from the requestAnimationFrame callback to the next task: style, layout and paint recording together; not compositor, not presentation";

export type LayerAction = { panel: "drawer" | "shelf"; source: "trusted-pointer" | "trusted-key"; criterion: "halfway" | "reduced-settlement" | "key-settlement"; reduced: boolean; target: string; at_ms: number; from: number; destination: number; observed: number | null; completed: boolean; samples: { at_ms: number; left: number }[] };

export type TodoAction = { at_ms: number; completed_at_ms: number | null; action: "insert" | "complete" | "fold" | "reorder"; targets: number[]; source: "rpc" | "synthetic-pointer" | "trusted-pointer"; completed: boolean };

export type PreferenceAction = {
  at_ms: number;
  reduced: boolean;
  phase: "warmup" | "sample" | "after-actions";
  previous_frame?: { at_ms: number; reduced: boolean } & Pick<PreferenceAction, "movement" | "glyphs" | "todos">;
  settlement?: { status: "pending" | "superseded" | "disposed" } | { status: "settled" | "moving" | "unavailable"; at_ms: number };
  todos?: {
    action_at_ms: number;
    action: TodoAction["action"];
    targets: number[];
    rows: { target: number; transform: string; from: string; to: string; x: number; y: number; progress: number }[];
  };
  glyphs?: { target: string; transform: string; degrees: number }[];
  movement?: { panel: "drawer" | "shelf"; target: string; action_at_ms: number; from: number; destination: number; observed: number; progress: number };
};

export type FrameReport = {
  probe: "roundup-frame-recorder";
  observer?: {
    viewport: { width: number; height: number; device_pixel_ratio: number };
    shelf_mode: string;
    fixture_failures: { at_ms: number; reason: string }[];
    layer_actions: LayerAction[];
    todo_actions?: TodoAction[];
    preference: PreferenceAction[];
    fixture?: Fixture;
    variant: "unqualified";
    native_qualification: string;
  };
  workload: string;
  refresh_hz: number;
  period_ms: number;
  engine: "chromium" | "webkit";
  timer_resolution_ms: number;
  user_agent: string;
  sample: Series;
  idle: Series;
  stages: {
    scheduling: { status: "measured"; meets_thresholds: boolean | null };
    update: UpdateStage;
    style: Unmeasured;
    layout: Unmeasured;
    paint: Unmeasured;
    compositor: Unmeasured;
    presentation: Unmeasured;
  };
  performance_entry_types: string[];
  /** Epoch milliseconds align the page sample with a separately recorded native trace. */
  windows_epoch_ms?: { sample_start: number; sample_end: number; idle_end: number };
  invalid: string[];
  verdict: "pass" | "fail" | "invalid";
  exit: 0 | 1 | 2;
};

/** Nearest rank, the same rule as `crates/perf`. */
const percentile = (sorted: number[], share: number): number =>
  sorted.length === 0 ? 0 : (sorted[Math.max(Math.ceil(share * sorted.length), 1) - 1] ?? 0);

const series = (intervals: number[], period: number): Series => {
  const sorted = [...intervals].sort((a, b) => a - b);
  const long = intervals.filter((interval) => interval > 1.5 * period).length;

  return {
    n: intervals.length,
    p50: percentile(sorted, 0.5),
    p95: percentile(sorted, 0.95),
    p99: percentile(sorted, 0.99),
    max: percentile(sorted, 1),
    long_count: long,
    long_rate: intervals.length === 0 ? 0 : long / intervals.length,
    intervals,
  };
};

export type Facts = {
  workload: string;
  hz: number;
  engine: "chromium" | "webkit";
  timerResolutionMs: number;
  userAgent: string;
  sample: number[];
  idle: number[];
  hidden: boolean;
  completed: boolean;
  actionsDone: boolean;
  update?: number[];
  entryTypes?: string[];
  stalled?: boolean;
};

/** A pass covers scheduling only, never presentation. */
export const buildReport = (facts: Facts): FrameReport => {
  const period = 1000 / facts.hz;
  const sample = series(facts.sample, period);
  const idle = series(facts.idle, period);
  const update = facts.update ?? [];
  const entryTypes = facts.entryTypes ?? [];
  const spent = series(update, period);

  const updateStage: UpdateStage =
    update.length === 0
      ? { status: "unmeasured", reason: "the run recorded no frame update" }
      : { status: "measured", scope: UPDATE_SCOPE, n: spent.n, p50: spent.p50, p95: spent.p95, p99: spent.p99, max: spent.max, intervals: update };

  const invalid = [
    ...(Math.max(...facts.sample, ...facts.idle, 0) > STALL_MS ? ["the frame clock stopped (an interval over 1 s)"] : []),
    ...(facts.stalled ? ["the frame clock delivered no frame before the wall-clock bound"] : []),
    ...(facts.hidden ? ["the window was hidden during the run"] : []),
    ...(facts.completed ? [] : ["the sample ended early"]),
    ...(facts.actionsDone ? [] : ["the workload's actions did not complete"]),
    ...(facts.timerResolutionMs > period ? ["the timer resolution is coarser than the refresh period"] : []),
  ];

  const meets = invalid.length > 0 ? null : sample.p95 <= 1.5 * period && sample.p99 <= 3 * period && sample.long_rate <= 0.05 && sample.max <= MAX_INTERVAL_MS;

  return {
    probe: "roundup-frame-recorder",
    workload: facts.workload,
    refresh_hz: facts.hz,
    period_ms: period,
    engine: facts.engine,
    timer_resolution_ms: facts.timerResolutionMs,
    user_agent: facts.userAgent,
    sample,
    idle,
    stages: {
      scheduling: { status: "measured", meets_thresholds: meets },
      update: updateStage,
      style: unmeasured("style"),
      layout: unmeasured("layout"),
      paint: unmeasured("paint"),
      compositor: unmeasured("compositor"),
      presentation: { status: "unmeasured", reason: presentationReason(entryTypes) },
    },
    performance_entry_types: entryTypes,
    invalid,
    verdict: invalid.length > 0 ? "invalid" : meets ? "pass" : "fail",
    exit: invalid.length > 0 ? 2 : meets ? 0 : 1,
  };
};

const refreshHz = (warmup: number[]): number => {
  const median = percentile([...warmup].sort((a, b) => a - b), 0.5);
  const rate = median > 0 ? 1000 / median : 60;

  return REFRESH_RATES.reduce((best, hz) => (Math.abs(hz - rate) < Math.abs(best - rate) ? hz : best));
};

export type Frames = {
  frame(callback: (at: number) => void): void;
  hidden(): boolean;
  /** Milliseconds on the clock the frame timestamps use. */
  now(): number;
  afterUpdate(callback: () => void): void;
  after(ms: number, callback: () => void): void;
};

const WALL_MARGIN_MS = 10_000;

export const recordFrames = (
  frames: Frames,
  describe: Pick<Facts, "workload" | "engine" | "timerResolutionMs" | "userAgent" | "entryTypes"> & { timeOriginMs?: number },
  actions: () => Promise<boolean>,
  windows: Windows = PROTOCOL,
): Promise<FrameReport> =>
  new Promise((resolve) => {
    const warmup: number[] = [];
    const sample: number[] = [];
    const idle: number[] = [];
    const update: number[] = [];
    let start: number | null = null;
    let previous: number | null = null;
    let hidden = false;
    let actionsDone = false;
    let began = false;
    let finished = false;

    const finish = (completed: boolean, stalled = false) => {
      if (finished) return;

      finished = true;
      const report = buildReport({ ...describe, hz: refreshHz(warmup), sample, idle, update, hidden, completed, actionsDone, stalled });

      if (start !== null && describe.timeOriginMs !== undefined) {
        const sampleStart = describe.timeOriginMs + start + windows.warmup;

        report.windows_epoch_ms = { sample_start: sampleStart, sample_end: sampleStart + windows.sample, idle_end: sampleStart + windows.sample + windows.idle };
      }

      resolve(report);
    };

    // A webview that stops delivering frames (occluded, throttled) would otherwise leave the run silent, and the runner with no line to read.
    frames.after(windows.warmup + windows.sample + windows.idle + WALL_MARGIN_MS, () => finish(false, true));

    const tick = (at: number) => {
      if (finished) return;

      start ??= at;

      hidden ||= frames.hidden();

      const into = at - start;
      const interval = previous === null ? null : at - previous;

      previous = at;

      if (into >= windows.warmup + windows.sample + windows.idle) return finish(true);

      if (interval !== null) {
        if (into < windows.warmup) warmup.push(interval);
        else if (into < windows.warmup + windows.sample) {
          sample.push(interval);

          const begun = frames.now();

          frames.afterUpdate(() => {
            if (!finished) update.push(frames.now() - begun);
          });
        } else idle.push(interval);
      }

      if (into >= windows.warmup && !began) {
        began = true;
        void actions().then((done) => (actionsDone = done));
      }

      frames.frame(tick);
    };

    frames.frame(tick);
  });
