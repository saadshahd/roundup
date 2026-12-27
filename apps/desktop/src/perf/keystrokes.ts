import type { KeystrokeSample } from "@contracts/terminal/KeystrokeSample";
import type { Calibration } from "./calibration";

export const PATIENCE_MS = 500;

export const LATE_MS = 2000;

export const WARMUP_KEYS = 100;

export type Summary = { n: number; dropped: number } & (
  | { p50: number; p95: number; p99: number; max: number }
  | { error: string; p50: null; p95: null; p99: null; max: null }
);

export const percentile = (sorted: number[], share: number): number => {
  const value = sorted[Math.max(Math.ceil(share * sorted.length), 1) - 1];

  if (value === undefined)
    throw new Error("no key was echoed and rendered after the warm-up");

  return value;
};

export const BOUNDARIES = ["keydown", "input", "encoding", "encoded", "dispatched", "received", "written", "read", "replied", "arrived", "parsed", "rendered"] as const;

type Boundary = (typeof BOUNDARIES)[number];

type Marks = Partial<Record<Boundary, number>>;

export type HopSummary = { n: number; p50: number | null; p95: number | null };

type Pending = { key: number; at: number; echoed: boolean; counted: () => void; marks: Marks };

type Cursor = { cell: number; cols: number };

export type InputState = { connected: boolean; focused: boolean };

type Drop = { key: number; first: number | null; cols: number | null; cursor: number | null; input: InputState | null; marks: Marks };

const waitsToWrap = ({ cell, cols }: Cursor, place: number): boolean => cell === place - 1 && place % cols === 0;

const cursorCell = (frame: string): Cursor | null => {
  const header = /\x1b\]7502;(\d+);\d+;\d+;(\d+);/.exec(frame);
  const cursor = [...frame.matchAll(/\x1b\[(\d+);(\d+)H/g)].at(-1);

  if (!header || !cursor) return null;

  const cols = Number(header[1]);

  return { cell: (Number(header[2]) + Number(cursor[1]) - 1) * cols + Number(cursor[2]) - 1, cols };
};

export const createKeystrokeProbe = (now: () => number, typed: string, target: () => string | null, run?: string, viewing = false) => {
  let latencies: { key: number; ms: number }[] = [];
  let finished: { key: number; marks: Marks }[] = [];
  let dispatched: Marks | null = null;
  const records = new Map<string, Pending>();
  const tails = { arrived: "", parsed: "" };
  const marker = (key: number) => `\x1b]777;${run}-${key}\x07${typed}`;

  const matching = (text: string): Pending[] => [...text.matchAll(/\x1b\]777;[a-zA-Z0-9-]+-[0-9]{1,6}\x07/g)].flatMap(match => {
    const token = match[0] + typed;
    const record = records.get(token);

    return record && text.startsWith(typed, match.index + match[0].length) ? [record] : [];
  });

  const cursors = new Map<string, Cursor>();
  let base: number | null = null;
  let overdue: { record: Pending; came: () => void } | null = null;
  let doubtful: number | null = null;

  const cursor = (): Cursor | null => cursors.get(target() ?? "") ?? null;

  const withdraw = (after: number) => {
    droppedKeys.push(...latencies.flatMap(({ key }) => (key > after ? [key] : [])));
    latencies = latencies.filter(({ key }) => key <= after);
    finished = finished.filter(({ key }) => key <= after);
    doubtful = keys - 1;
  };

  const passed = (at: Cursor, awaited: Pending | undefined) => {
    if (doubtful === null || base === null || at.cell <= base + (awaited ? 1 : 0)) return;

    withdraw(doubtful);

    if (!awaited) base = at.cell;
  };

  const framed = (bytes: Uint8Array, id: string, boundary: "arrived" | "parsed") => {
    const frame = new TextDecoder().decode(bytes);
    const at = cursorCell(frame);

    if (!at) return;

    if (boundary === "parsed") cursors.set(id, at);

    if (id !== target()) return;

    const awaited = pending ?? overdue?.record;

    if (boundary === "parsed") passed(at, awaited);

    if (!awaited || base === null) return;

    const echo = base + 1;

    if (at.cell !== echo && !(waitsToWrap(at, echo) && frame.includes(typed))) return;

    awaited.marks[boundary] ??= now();

    if (boundary === "arrived") return;

    awaited.echoed = true;

    if (!overdue) return;

    base = echo;
    overdue.came();
    overdue = null;
  };

  const drop = (record: Pending, input: InputState | null) => {
    const at = cursor();

    droppedKeys.push(record.key);
    firstDrop ??= { key: record.key, first: base, cols: at?.cols ?? null, cursor: at?.cell ?? null, input, marks: record.marks };
    record.counted();
    pending = null;
  };

  const batch = (bytes?: readonly number[]): Pending[] => run === undefined
    ? pending ? [pending] : []
    : matching(new TextDecoder().decode(Uint8Array.from(bytes ?? [])));

  const output = (bytes: Uint8Array, boundary: "arrived" | "parsed") => {
    const at = now();
    const previous = tails[boundary].length;
    const text = tails[boundary] + new TextDecoder().decode(bytes);

    for (const record of matching(text)) {
      const end = text.indexOf(marker(record.key)) + marker(record.key).length;

      if (end <= previous) continue;

      if (record.marks[boundary] !== undefined) {
        delete record.marks.dispatched;
        continue;
      }

      record.marks[boundary] = at;

      if (boundary === "parsed" && record === pending) record.echoed = true;
    }

    tails[boundary] = text.slice(-100);
  };

  const droppedKeys: number[] = [];
  let pending: Pending | null = null;
  let keys = 0;
  let unsent = 0;
  let firstDrop: Drop | null = null;

  return {
    keydown: (): Promise<void> =>
      new Promise((resolve) => {
        if (pending) drop(pending, null);

        base ??= cursor()?.cell ?? null;

        const at = now();

        pending = { key: keys, at, echoed: false, counted: resolve, marks: { keydown: at } };
        records.set(marker(keys), pending);
        keys += 1;
      }),
    frame: (text: string, id: string): string =>
      run !== undefined && id === target() && pending && text === typed ? marker(pending.key) : text,
    written: (bytes: Uint8Array, id: string) => {
      if (viewing) {
        framed(bytes, id, "parsed");

        return;
      }

      if (id !== target()) return;

      if (run !== undefined) {
        output(bytes, "parsed");

        return;
      }

      if (pending && new TextDecoder().decode(bytes) === typed) {
        pending.echoed = true;
        pending.marks.parsed ??= now();
      }
    },
    input: (id: string) => {
      if (id !== target()) return;

      if (pending) pending.marks.input ??= now();
    },
    encoding: (id: string, bytes?: readonly number[]) => {
      if (id !== target()) return;

      const at = now();

      for (const record of batch(bytes)) if (record.marks.input !== undefined) record.marks.encoding ??= at;
    },
    encoded: (id: string, bytes?: readonly number[]) => {
      if (id !== target()) return;

      const at = now();

      for (const record of batch(bytes)) if (record.marks.input !== undefined) record.marks.encoded ??= at;
    },
    dispatched: (id: string, bytes?: readonly number[]) => {
      if (id !== target()) return;

      const at = now();

      for (const record of batch(bytes)) {
        if (record.marks.input === undefined || record.marks.dispatched !== undefined) continue;
        record.marks.dispatched = at;
        dispatched = record.marks;
      }
    },
    replied: (id: string, bytes?: readonly number[]) => {
      if (id !== target()) return;

      const at = now();

      if (run !== undefined) {
        for (const record of batch(bytes)) record.marks.replied ??= at;
      } else if (dispatched && dispatched.replied === undefined) dispatched.replied = now();
      dispatched = null;
    },
    daemon: (samples: KeystrokeSample[], calibration: Calibration) => {
      for (const sample of samples) {
        for (const record of matching(sample.token)) {
          if (sample.ambiguous || sample.received === null || sample.written === null || sample.read === null) continue;
          record.marks.received = sample.received - calibration.offset_ms;
          record.marks.written = sample.written - calibration.offset_ms;
          record.marks.read = sample.read - calibration.offset_ms;
        }
      }
    },
    arrived: (bytes: Uint8Array, id: string) => {
      if (viewing) {
        framed(bytes, id, "arrived");

        return;
      }

      if (id !== target()) return;

      if (run !== undefined) {
        output(bytes, "arrived");

        return;
      }

      if (pending && new TextDecoder().decode(bytes) === typed) pending.marks.arrived ??= now();
    },
    rendered: (id: string) => {
      if (id !== target()) return;

      if (!pending?.echoed) return;

      pending.marks.rendered = now();
      finished.push({ key: pending.key, marks: pending.marks });
      latencies.push({ key: pending.key, ms: pending.marks.rendered - pending.at });
      pending.counted();
      pending = null;

      if (base !== null) base += 1;
    },
    abandon: (input?: () => InputState): Promise<void> | null => {
      if (!pending) return null;

      const record = pending;

      drop(record, input?.() ?? null);

      if (!viewing) return null;

      if (record.echoed) {
        if (base !== null) base += 1;

        return null;
      }

      return new Promise((came) => {
        overdue = { record, came };
      });
    },
    settle: () => {
      if (!overdue) return;

      const at = cursor();

      doubtful ??= overdue.record.key;
      overdue = null;

      if (at && !(base !== null && waitsToWrap(at, base))) base = at.cell;
    },
    firstDrop: () => {
      if (!firstDrop) return null;

      const { marks, ...drop } = firstDrop;
      const pressed = marks.keydown ?? 0;

      return { ...drop, reached_ms: Object.fromEntries(Object.entries(marks).map(([boundary, at]) => [boundary, at - pressed])) };
    },
    hops: (skip: number) => {
      const sample = (from: Boundary, to: Boundary): HopSummary => {
        const spans = finished
          .flatMap(({ key, marks }) => {
            const a = marks[from];
            const b = marks[to];

            return key >= skip && a !== undefined && b !== undefined ? [b - a] : [];
          })
          .sort((x, y) => x - y);

        return spans.length === 0
          ? { n: 0, p50: null, p95: null }
          : { n: spans.length, p50: percentile(spans, 0.5), p95: percentile(spans, 0.95) };
      };

      return {
        keydown_to_input: sample("keydown", "input"),
        input_to_dispatch: sample("input", "dispatched"),
        input_to_encoded: sample("input", "encoded"),
        input_to_encoding: sample("input", "encoding"),
        encoding_to_encoded: sample("encoding", "encoded"),
        encoded_to_dispatch: sample("encoded", "dispatched"),
        dispatch_to_echo_event: sample("dispatched", "arrived"),
        dispatch_to_daemon: sample("dispatched", "received"),
        daemon_to_write: sample("received", "written"),
        write_to_echo_read: sample("written", "read"),
        echo_read_to_event: sample("read", "arrived"),
        echo_event_to_parsed: sample("arrived", "parsed"),
        parsed_to_frame: sample("parsed", "rendered"),
        write_reply: sample("dispatched", "replied"),
      };
    },
    unsent: (count: number) => {
      unsent += count;
    },
    summary: (skip: number): Summary => {
      const sorted = latencies
        .flatMap(({ key, ms }) => (key >= skip ? [ms] : []))
        .sort((a, b) => a - b);

      const dropped = droppedKeys.length + unsent;

      if (sorted.length === 0) return {
        error: "no key was echoed and rendered after the warm-up",
        n: 0, dropped, p50: null, p95: null, p99: null, max: null,
      };

      return {
        n: sorted.length,
        dropped,
        p50: percentile(sorted, 0.5),
        p95: percentile(sorted, 0.95),
        p99: percentile(sorted, 0.99),
        max: percentile(sorted, 1),
      };
    },
  };
};

export type KeystrokeProbe = ReturnType<typeof createKeystrokeProbe>;

export type Surroundings = {
  press(): void;
  sleep(ms: number): Promise<void>;
  random(): number;
  expired(): boolean;
  input?(): InputState;
};

export const typeKeys = async (
  probe: KeystrokeProbe,
  surroundings: Surroundings,
  count: number,
): Promise<void> => {
  for (let key = 0; key < count; key += 1) {
    if (surroundings.expired()) {
      probe.unsent(count - key);

      return;
    }

    const echoed = probe.keydown();

    surroundings.press();
    await Promise.race([echoed, surroundings.sleep(PATIENCE_MS)]);

    const late = probe.abandon(surroundings.input);

    if (late) {
      await Promise.race([late, surroundings.sleep(LATE_MS)]);
      probe.settle();
    }

    await surroundings.sleep(20 + surroundings.random() * 20);
  }
};
