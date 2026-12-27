import type { App, AppSeam } from "../app/seam";
import type { Calibration, Exchange } from "./calibration";
import { toBase64 } from "../terminal/base64";
import { createRecorder } from "./recorder";
import { createNativeGpuEmulators } from "../terminal/nativeEmulator";
import type { Emulator } from "../terminal/emulator";
import { PATIENCE_MS, WARMUP_KEYS, typeKeys } from "./keystrokes";
import type { HopSummary, KeystrokeProbe, Summary } from "./keystrokes";
import type { Series, SwitchParts, SwitchStep } from "./switch_run";
import { prepareFixture } from "./fixture";
import { SWITCH_PROBE } from "./switch";
import { listedTerminalNames, runSwitchWorkload } from "./switch_run";

const KEYS = 1000;

export const READY = "ready";

export const SETUP_BOUND_MS = 60_000;

const FRAMES_BOUND_MS = 10_000;

export const TYPING_BOUND_MS = 150_000;

const FRAMES = 60;

const WRITE_CHUNK = 4096;

export const writeInChunks = async (bytes: Uint8Array, write: (chunk: Uint8Array) => Promise<void>): Promise<void> => {
  for (let at = 0; at < bytes.length; at += WRITE_CHUNK) await write(bytes.subarray(at, at + WRITE_CHUNK));
};

export const PROBE_STARTED = "roundup-keystroke-probe started";

export const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

export const bounded = <T>(work: Promise<T>, ms: number, step: string): Promise<T> =>
  Promise.race([work, sleep(ms).then(() => Promise.reject(new Error(`${step} did not finish within ${ms} ms`)))]);

export const pollUntil = <T>(look: () => Promise<T | null>, ms: number, step: string): Promise<T> => {
  let live = true;

  const poll = async (): Promise<T> => {
    while (live) {
      const found = await look();

      if (found !== null && live) return found;

      await sleep(50);
    }

    throw new Error(`${step} did not finish within ${ms} ms`);
  };

  return bounded(poll(), ms, step).finally(() => {
    live = false;
  });
};

export const appears = <T>(find: () => T | null, what: string): Promise<T> =>
  new Promise((resolve, reject) => {
    const found = find();

    if (found) return resolve(found);

    const watch = new MutationObserver(() => {
      const next = find();

      if (!next) return;

      watch.disconnect();
      resolve(next);
    });

    watch.observe(document.body, { childList: true, subtree: true, attributes: true });
    setTimeout(() => {
      watch.disconnect();
      reject(new Error(`${what} did not appear within ${SETUP_BOUND_MS} ms`));
    }, SETUP_BOUND_MS);
  });

export const frameMs = (step: string): Promise<number> =>
  new Promise((resolve, reject) => {
    let first = 0;

    let seen = 0;

    let done = false;

    const tick = (at: number) => {
      if (done) return;

      if (seen === 0) first = at;

      seen += 1;

      if (seen === FRAMES) {
        done = true;
        clearTimeout(timer);
        resolve((at - first) / (FRAMES - 1));
      } else requestAnimationFrame(tick);
    };

    const timer = setTimeout(() => {
      done = true;
      reject(new Error(`${step} did not finish within ${FRAMES_BOUND_MS} ms: ${seen} of ${FRAMES} animation frames, document.visibilityState ${document.visibilityState}`));
    }, FRAMES_BOUND_MS);

    requestAnimationFrame(tick);
  });

export const timerResolutionMs = (): number => {
  let smallest = Infinity;

  for (let read = 0, last = performance.now(); read < 100_000; read += 1) {
    const at = performance.now();

    if (at > last) smallest = Math.min(smallest, at - last);

    last = at;
  }

  return smallest;
};

type Readings = Summary & {
  hops: Record<string, HopSummary>;
  first_drop: ReturnType<KeystrokeProbe["firstDrop"]>;
  hop_uncertainty_ms: number;
  calibration: Calibration;
  keys: number;
  patience_ms: number;
  renderer: "webgl" | "dom" | "gpu";
  agent_input_ms: number;
  frame_ms: number;
  timer_resolution_ms: number;
  device_pixel_ratio: number;
  user_agent: string;
  switcher_open_p95_ms: number;
  switch_p95_ms: number;
  switcher_open: Series;
  switch: Series;
  switch_steps: SwitchStep[];
  switch_parts: SwitchParts;
};

type PerfReport = Partial<Readings> & { error?: string };

export const INPUT = "textarea.xterm-helper-textarea, .gpu-terminal-sentinel";

export const press = (target: HTMLElement) => {
  if (!(target instanceof HTMLTextAreaElement)) {
    target.dispatchEvent(new KeyboardEvent("keydown", { key: "a", code: "KeyA", keyCode: 65, bubbles: true, cancelable: true }));

    return;
  }

  const textarea = target;
  const down = new KeyboardEvent("keydown", { key: "a", code: "KeyA", keyCode: 65, bubbles: true, cancelable: true });

  if (textarea.dispatchEvent(down)) {
    textarea.dispatchEvent(new KeyboardEvent("keypress", { key: "a", charCode: 97, keyCode: 97, bubbles: true, cancelable: true }));
  }

  textarea.dispatchEvent(new KeyboardEvent("keyup", { key: "a", code: "KeyA", keyCode: 65, bubbles: true }));
};

const hasReadyLine = (text: string) => text.includes(`\n${READY}\n`) || text.includes(`\n${READY}\r\n`);

export const reportTerminal = <E extends Pick<Emulator, "write">>(create: (id: string) => E) => {
  let target: string | null = null;
  let expected: string | null = null;
  const ready = new Set<string>();
  let announce: () => void = () => {};

  const printed = new Promise<void>((resolve) => (announce = resolve));

  return {
    printed,
    select: (id: string) => {
      expected = id;

      if (ready.has(id)) { target = id; announce(); }
    },
    recovered: (id: string) => {
      if (id === expected && target === null) { target = id; announce(); }
    },
    target: () => target,
    input: () => [...document.querySelectorAll<HTMLElement>(".bubble[data-bubble]")]
      .find((bubble) => bubble.dataset.bubble === target)
      ?.querySelector<HTMLElement>(INPUT) ?? null,
    createEmulator: (id: string): E => {
      const emulator = create(id);
      const decoder = new TextDecoder();
      let tail = "\n";

      return {
        ...emulator,
        write: (bytes, parsed) =>
          emulator.write(bytes, () => {
            if (target === null) {
              const text = tail + decoder.decode(bytes, { stream: true });

              if (hasReadyLine(text)) {
                ready.add(id);

                if (id === expected) { target = id; announce(); }
              }

              tail = text.slice(-(READY.length + 2));
            }

            parsed?.();
          }),
      };
    },
  };
};

const readyTerminal = async (app: Pick<AppSeam, "rpc">, terminal: ReturnType<typeof reportTerminal>, id: string): Promise<void> => {
  terminal.select(id);
  let reading = true;

  const retained = async () => {
    let after = 0;
    let tail = "\n";

    while (reading && terminal.target() === null) {
      const read = await bounded(app.rpc("terminal.read", { id, after, reader: null, max: null }), SETUP_BOUND_MS, "the shell Terminal's retained output");

      if (!reading) return;

      const text = (read.from === after ? tail : "") + read.text;

      if (hasReadyLine(text)) {
        terminal.recovered(id);

        return;
      }

      tail = text.slice(-(READY.length + 2));

      if (read.next <= after || !read.truncated) await sleep(50);
      after = read.next;
    }
  };

  try {
    await bounded(Promise.race([terminal.printed, retained()]), SETUP_BOUND_MS, `the shell Terminal's ${READY} line`);
  } finally {
    reading = false;
  }
};

export const terminalReady = async (app: Pick<AppSeam, "rpc">, terminal: ReturnType<typeof reportTerminal>, beforeMeasure?: (input: HTMLElement) => Promise<void>, agentShown: (ms: number) => void = () => {}): Promise<HTMLElement> => {
  const create = await appears(
    () => [...document.querySelectorAll("button")].find((button) => ["Create", "New Workstream"].includes(button.getAttribute("aria-label") ?? "") && button.getAttribute("aria-disabled") !== "true") ?? null,
    "the new Workstream button",
  );

  const asked = performance.now();

  create.click();

  if (create.getAttribute("aria-label") === "Create") {
    const workstream = await appears(() => document.querySelector<HTMLElement>('[role="menuitem"][data-value="workstream"]'), "the Workstream menu item");
    workstream.click();
  }

  await appears(() => document.querySelector('[role="treeitem"][aria-selected="true"]'), "the new Workstream's selected row");
  await appears(
    () => [...document.querySelectorAll(INPUT)].find((input) => !input.closest(".bubble[data-bubble]")) ?? null,
    "the new Workstream's Agent input",
  );
  agentShown(performance.now() - asked);

  const open = async () => {
    const existing = new Set([...document.querySelectorAll<HTMLElement>(".bubble[data-bubble]")].map((bubble) => bubble.dataset.bubble));

    document.dispatchEvent(new KeyboardEvent("keydown", { key: "t", code: "KeyT", metaKey: true, bubbles: true, cancelable: true }));

    const fresh = () => [...document.querySelectorAll<HTMLElement>(".bubble[data-bubble]")].filter((bubble) => !existing.has(bubble.dataset.bubble));

    await appears(() => fresh()[0]?.querySelector<HTMLElement>(INPUT) ?? null, "the shell Terminal's input");

    const listed = async () => {
      const ids = new Set((await app.rpc("terminal.list", null)).map((terminal) => terminal.id));

      return fresh().find((bubble) => ids.has(bubble.dataset.bubble!))?.querySelector<HTMLElement>(INPUT) ?? null;
    };

    return pollUntil(listed, SETUP_BOUND_MS, "the shell Terminal's id from the Daemon");
  };

  if (beforeMeasure) await beforeMeasure(await open());
  const input = await open();

  const id = input.closest<HTMLElement>(".bubble[data-bubble]")!.dataset.bubble!;

  await readyTerminal(app, terminal, id);

  input.focus();

  return input;
};

type FloodEvidence = { id: string; command: string; opened: boolean; samples: { at_ms: number; bytes: number; state: "visible" | "folded" }[]; bytes: number; bytes_per_second: number; interval_ms: number };

const SILENCE_WINDOW_MS = 500;

const SAMPLE_EVERY_MS = 1000;

export const startFlood = async (app: Pick<AppSeam, "rpc">, input: HTMLElement, retain: (evidence: FloodEvidence) => void = () => {}) => {
  const id = input.closest<HTMLElement>("[data-bubble]")!.dataset.bubble!;
  const evidence: FloodEvidence = { id, command: "/usr/bin/yes roundup-flood", opened: true, samples: [], bytes: 0, bytes_per_second: 0, interval_ms: 0 };

  retain(evidence);
  const readiness = reportTerminal(() => ({ write: (_bytes: Uint8Array) => {} }));

  await readyTerminal(app, readiness, id);
  await bounded(app.rpc("terminal.write", { id, data: toBase64(new TextEncoder().encode("yes roundup-flood\n")) }), SETUP_BOUND_MS, "the flood Terminal's producer start");
  let searching = true;

  try {
    await bounded((async () => {
      while (searching) {
        const read = await app.rpc("terminal.read", { id, after: 0, reader: null, max: 256 });

        if (read.text.includes("roundup-flood")) return;
        await sleep(50);
      }
    })(), SETUP_BOUND_MS, "the flood Terminal's active output");
  } finally {
    searching = false;
  }

  const sample = async () => {
    const asked = performance.now();
    const terminals = await bounded(app.rpc("terminal.list", null), SETUP_BOUND_MS, "the flood Terminal's liveness");

    if (!terminals.find(terminal => terminal.id === id)?.running) throw new Error("the flood Terminal's producer is missing or exited");
    const snapshot = await bounded(app.rpc("terminal.snapshot", { id }), SETUP_BOUND_MS, "the flood Terminal's byte count");
    const bubble = [...document.querySelectorAll<HTMLElement>("[data-bubble]")].find(element => element.dataset.bubble === id);

    if (!bubble) throw new Error("the opened flood Terminal disappeared");
    const at_ms = performance.now();
    evidence.samples.push({ at_ms, bytes: snapshot.after, state: bubble.hidden ? "folded" : "visible" });

    const window = evidence.samples.findLast(sample => asked - sample.at_ms >= SILENCE_WINDOW_MS);

    if (window && snapshot.after <= window.bytes) throw new Error("the flood Terminal's producer is silent");
    const first = evidence.samples[0]!;

    evidence.bytes = snapshot.after - first.bytes;
    evidence.interval_ms = at_ms - first.at_ms;
    evidence.bytes_per_second = evidence.interval_ms > 0 ? evidence.bytes * 1000 / evidence.interval_ms : 0;
  };

  const during = async (typing: (over: () => boolean) => Promise<void>) => {
    let over = false;

    const watching = async () => {
      while (!over) {
        await sleep(SAMPLE_EVERY_MS);
        await sample();
      }
    };

    const both = [typing(() => over), watching()].map(work => work.finally(() => { over = true; }));

    await Promise.allSettled(both);
    await Promise.all(both);
  };

  return { evidence, sample, during };
};

export const createKeystrokeRun = (app: AppSeam, workload: "idle" | "flood" = "idle", cwd = "", gpu = false) => {
  const run = crypto.randomUUID();
  const recorder = createRecorder(() => performance.now(), run, () => terminal.target(), undefined, gpu ? createNativeGpuEmulators : undefined);
  const { probe } = recorder;
  const terminal = reportTerminal(recorder.createEmulator);

  let floodEvidence: FloodEvidence | undefined;
  let flood: Awaited<ReturnType<typeof startFlood>> | undefined;

  const taken: PerfReport = {};
  const keep = (readings: PerfReport) => { Object.assign(taken, readings); };

  let framed = false;

  const keepFrames = async (step: string) => {
    framed = true;
    keep({ frame_ms: await frameMs(step) });
  };

  const report = async (id: string) => {
    const line = `PERF ${JSON.stringify({ probe: "roundup-keystroke-probe", workload, terminal_id: id, flood: floodEvidence, ...taken })}\n`;

    await writeInChunks(new TextEncoder().encode(line), async (data) => void (await bounded(app.rpc("terminal.write", { id, data: toBase64(data) }), SETUP_BOUND_MS, "the keystroke report write")));
  };

  const seedSwitcher = async (shell: string) => {
    await bounded(prepareFixture(app, cwd, shell), SETUP_BOUND_MS, "the tree-40 fixture setup");

    const before = (await app.rpc("terminal.list", null)).filter((row) => row.running).length;

    document.dispatchEvent(new KeyboardEvent("keydown", { key: "t", code: "KeyT", metaKey: true, bubbles: true, cancelable: true }));

    await bounded((async () => {
      while ((await app.rpc("terminal.list", null)).filter((row) => row.running).length <= before) await sleep(50);
    })(), SETUP_BOUND_MS, "the second shell Terminal");
  };

  const switchReport = async (shell: string) => {
    const probe = window[SWITCH_PROBE];

    if (!probe) throw new Error("the build has no Switcher probe");

    await seedSwitcher(shell);

    const { switcher_open, switch: switched, switch_steps, switch_parts } = await runSwitchWorkload({
      probe,
      sleep,
      random: Math.random,
      terminalNames: listedTerminalNames(await app.rpc("rail.tree", null), await app.rpc("terminal.list", null)),
      opened: (series) => keep({ switcher_open_p95_ms: series.p95, switcher_open: series }),
      target: () => document.querySelector<HTMLElement>(".gpu-terminal-sentinel:focus") ?? document.body,
      until: (find, ms) => new Promise<void>((resolve) => {
        const watch = new MutationObserver(() => find() && settle());
        const timer = setTimeout(() => settle(), ms);

        const settle = () => {
          watch.disconnect();
          clearTimeout(timer);
          resolve();
        };

        watch.observe(document.body, { childList: true, subtree: true, attributes: true });

        if (find()) settle();
      }),
    });

    keep({ switcher_open_p95_ms: switcher_open.p95, switch_p95_ms: switched.p95, switcher_open, switch: switched, switch_steps, switch_parts });
  };

  const measure = async () => {
    const textarea = await terminalReady(app, terminal, workload === "flood" ? async (input) => {
      await keepFrames("the display frames before flood");
      flood = await startFlood(app, input, (evidence) => { floodEvidence = evidence; });
      await flood.sample();
    } : undefined, (agent_input_ms) => keep({ agent_input_ms }));

    if (workload === "idle") await keepFrames("the display frames");
    const timerResolution = timerResolutionMs();
    const id = terminal.target();

    if (id === null) throw new Error("no ready Terminal for clock calibration");
    const exchanges: Exchange[] = [];

    const exchange = async () => {
      const sent = performance.now();
      const measured = await bounded(app.rpc("terminal.measure", { id, run }), SETUP_BOUND_MS, "Daemon keystroke clock");

      if (measured.at === null) throw new Error("invalid Daemon clock reading");
      exchanges.push({ sent, daemon: measured.at, received: performance.now() });

      return measured;
    };

    await exchange();
    await flood?.sample();
    const end = performance.now() + TYPING_BOUND_MS;

    const typing = (over: () => boolean) => typeKeys(probe, {
      press: () => press(textarea),
      sleep,
      random: Math.random,
      expired: () => over() || performance.now() > end,
      input: () => ({ connected: textarea.isConnected, focused: document.activeElement === textarea }),
    }, KEYS + WARMUP_KEYS);

    await (flood ? flood.during(typing) : typing(() => false));
    await flood?.sample();
    const measured = await exchange();

    keep({
      ...recorder.report(measured.samples, exchanges, timerResolution, WARMUP_KEYS),
      keys: KEYS,
      patience_ms: PATIENCE_MS,
      renderer: recorder.gpu ? "gpu" : recorder.webgl() ? "webgl" : "dom",
      timer_resolution_ms: timerResolution,
      device_pixel_ratio: window.devicePixelRatio,
      user_agent: navigator.userAgent,
    });

    if (workload === "idle") await switchReport(id);

    await report(id);
  };

  const failed = (message: string) => keep({ error: taken.error === undefined ? message : `${taken.error}; ${message}` });

  return {
    traced: (real: App): App => ({ ...real, forProject: (path) => recorder.traced(real.forProject(path)) }),
    createEmulator: terminal.createEmulator,
    start: async () => {
      try {
        await measure();
      } catch (failure) {
        failed(failure instanceof Error ? failure.message : String(failure));

        if (!framed) await keepFrames("the display frames after the failure").catch((error: Error) => failed(error.message));

        let id = terminal.target();

        if (id === null) {
          id = (await bounded(app.rpc("terminal.open", { workstream: null }), SETUP_BOUND_MS, "the diagnostic Terminal open")).terminal_id;
          await readyTerminal(app, terminal, id);
        }

        await report(id);
      }
    },
  };
};
