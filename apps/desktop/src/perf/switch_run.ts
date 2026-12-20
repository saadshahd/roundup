import { CHORDS } from "../keys/chords";
import { percentile } from "./keystrokes";

/** Samples of each kind thrown away first, and kept after them (`scenarios/perf.md` SP4). */
export const SWITCH_WARMUP = 10;

export const SWITCH_STEPS = 100;

type Probe = {
  samples: () => { open: number[]; switch: number[] };
  dropped: () => { open: number; switch: number };
  shown: (value: string) => boolean;
  log: () => { value: string; outcome: "pending" | "sample" | "dropped" }[];
};

type SwitchStep = { step: number; value: string; outcome: "sample" | "dropped" | "unmarked" };

export type Series = { n: number; dropped: number; p50: number; p95: number; p99: number; max: number };

/** Nearest rank over what remains after the warm-up; `dropped` counts only the drops after it. */
export const summarize = (all: number[], discard: number, dropped: number, name: "open" | "switch" = "open"): Series => {
  const sorted = all.slice(discard).sort((a, b) => a - b);

  if (sorted.length === 0) throw new Error(`no ${name} sample was taken after the warm-up`);

  return { n: sorted.length, dropped, p50: percentile(sorted, 0.5), p95: percentile(sorted, 0.95), p99: percentile(sorted, 0.99), max: sorted[sorted.length - 1]! };
};

type Deps = {
  probe: Probe;
  sleep: (ms: number) => Promise<void>;
  random: () => number;
  target?: () => EventTarget;
  /** Resolves when `find` holds in the DOM, or after `ms`. */
  until: (find: () => boolean, ms: number) => Promise<void>;
};

const key = (target: EventTarget, init: KeyboardEventInit) => target.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));

const field = () => document.querySelector<HTMLInputElement>(".switcher input");

const items = () => [...document.querySelectorAll<HTMLElement>(".switcher .app-combobox-item")];

const highlighted = () => document.querySelector<HTMLElement>(".switcher .app-combobox-item[data-highlighted]")?.dataset.value;

/** The key registry's press for opening the Switcher, as a keydown init (`meta+shift+KeyP`), so a rebind moves the probe with it. */
export const openInit = (press = CHORDS["switcher.open"].presses[0] ?? ""): KeyboardEventInit => {
  const parts = press.split("+");
  const code = parts[parts.length - 1] ?? "";
  const has = (name: string) => parts.includes(name);
  const letter = code.startsWith("Key") ? code.slice(3) : code;

  return { key: has("shift") ? letter : letter.toLowerCase(), code, metaKey: has("meta"), shiftKey: has("shift"), ctrlKey: has("ctrl"), altKey: has("alt") };
};

const chord = (target: EventTarget) => {
  key(target, openInit());
};

const kindOf = (value: string) => (value.startsWith("action:") ? "action" : value.startsWith("terminal:") ? "terminal" : "agent");

/**
 * SP4: two loops, each step 150 to 250 ms after the last. The open loop presses the registry's Switcher chord then `Esc`; the switch loop opens the Switcher and presses `⏎`
 * onto an Agent and, on the next turn, onto a Terminal. The samples themselves come from the SP2 and SP3 marks of `createSwitchProbe`.
 */
export const runSwitchWorkload = async ({ probe, sleep, random, until, target: chordTarget = () => document.body }: Deps) => {
  const pause = () => sleep(150 + random() * 100);
  const total = SWITCH_WARMUP + SWITCH_STEPS;

  let after = { open: 0, switch: 0 };
  let discard = { open: 0, switch: 0 };

  for (let step = 0; step < total; step += 1) {
    chord(chordTarget());
    await until(() => field() !== null && items().length > 0, 600);
    key(field() ?? document.body, { key: "Escape", code: "Escape" });
    await until(() => field() === null, 600);
    await pause();

    if (step === SWITCH_WARMUP - 1) {
      discard.open = probe.samples().open.length;
      after.open = probe.dropped().open;
    }
  }

  let last = { agent: "", terminal: "" };
  const marked: { step: number; value: string; at: number | null }[] = [];

  for (let step = 0; step < total; step += 1) {
    const wanted = step % 2 === 0 ? "agent" : "terminal";

    chord(chordTarget());
    await until(() => field() !== null && items().length > 0, 600);

    const input = field();
    const target = items().find((item) => kindOf(item.dataset.value ?? "") === wanted && item.dataset.value !== last[wanted] && !probe.shown(item.dataset.value ?? ""));

    if (input && target) {
      const value = target.dataset.value ?? "";

      // Arrow to the entry by key, as the user does: the list stops at either end and a highlight lands after its keydown.
      for (let hop = 0; hop < items().length && highlighted() !== value; hop += 1) {
        const from = highlighted();
        const rows = items().map((item) => item.dataset.value);
        const arrow = rows.indexOf(value) > rows.indexOf(from) ? "ArrowDown" : "ArrowUp";

        key(input, { key: arrow, code: arrow });
        await until(() => highlighted() !== from, 600);
      }

      if (highlighted() !== value) throw new Error(`switch step ${step + 1} could not highlight ${value} in the Switcher`);

      const before = probe.log().length;

      last[wanted] = value;
      key(input, { key: "Enter", code: "Enter" });
      marked.push({ step: step + 1, value, at: probe.log().length > before ? before : null });
    } else {
      // A Project without both kinds is not the SP4 seed: a skipped step would shorten the sample unseen.
      throw new Error(`the Switcher has no ${wanted} that is not already shown to switch to at step ${step + 1}`);
    }

    await until(() => field() === null, 600);
    await pause();

    if (step === SWITCH_WARMUP - 1) {
      discard.switch = probe.samples().switch.length;
      after.switch = probe.dropped().switch;
    }
  }

  await until(() => probe.log().every((entry) => entry.outcome !== "pending"), 1000);

  const entries = probe.log();

  const switch_steps: SwitchStep[] = marked.map(({ step, value, at }) => ({
    step,
    value,
    outcome: at === null ? "unmarked" : entries[at]?.outcome === "sample" ? "sample" : "dropped",
  }));

  const unmarked = switch_steps.find((entry) => entry.outcome === "unmarked");

  if (unmarked) throw new Error(`switch step ${unmarked.step} onto ${unmarked.value} was never marked: the probe took no sample for it`);

  const samples = probe.samples();
  const dropped = probe.dropped();

  return {
    switcher_open: summarize(samples.open, discard.open, dropped.open - after.open, "open"),
    switch: summarize(samples.switch, discard.switch, dropped.switch - after.switch, "switch"),
    switch_steps,
  };
};
