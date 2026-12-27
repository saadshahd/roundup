import type { RailNode } from "@contracts/agent/RailNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { CHORDS } from "../keys/chords";
import { terminalThings } from "../switcher/entries";
import { percentile } from "./keystrokes";
import type { SwitchLine, SwitchPart } from "./switch_line";

export const SWITCH_WARMUP = 10;

export const SWITCH_STEPS = 100;

type Probe = {
  samples: () => { open: number[]; switch: number[] };
  dropped: () => { open: number; switch: number };
  shown: (value: string) => boolean;
  selected: () => void;
  log: () => ({ value: string; outcome: "pending" | "sample" | "dropped" } & SwitchLine)[];
};

type SwitchKind = "agent" | "terminal";

export type SwitchStep = { step: number; value: string; kind: SwitchKind; outcome: "sample" | "dropped" | "unmarked" } & SwitchLine;

export type PartSeries = { n: number; p50: number; p95: number };

export type SwitchParts = Record<SwitchKind, Partial<Record<SwitchPart, PartSeries>>>;

export type Series = { n: number; dropped: number; p50: number; p95: number; p99: number; max: number };

export const summarize = (all: number[], discard: number, dropped: number, name: "open" | "switch" = "open"): Series => {
  const sorted = all.slice(discard).sort((a, b) => a - b);

  if (sorted.length === 0) throw new Error(`no ${name} sample was taken after the warm-up`);

  return { n: sorted.length, dropped, p50: percentile(sorted, 0.5), p95: percentile(sorted, 0.95), p99: percentile(sorted, 0.99), max: sorted[sorted.length - 1]! };
};

const partsOf = (steps: readonly SwitchStep[]): SwitchParts => {
  const partsFor = (kind: SwitchKind) => {
    const taken: Partial<Record<SwitchPart, number[]>> = {};

    // SAFETY: a SwitchLine's parts hold only SwitchPart keys; Object.entries widens them to string.
    for (const step of steps) if (step.kind === kind) for (const [part, ms] of Object.entries(step.parts) as [SwitchPart, number][]) (taken[part] ??= []).push(ms);

    return Object.fromEntries(Object.entries(taken).map(([part, all]) => {
      const sorted = all.sort((a, b) => a - b);

      return [part, { n: sorted.length, p50: percentile(sorted, 0.5), p95: percentile(sorted, 0.95) }];
    }));
  };

  return { agent: partsFor("agent"), terminal: partsFor("terminal") };
};

const NO_LINE: SwitchLine = { parts: {}, painter: null, context: null };

type Deps = {
  probe: Probe;
  sleep: (ms: number) => Promise<void>;
  random: () => number;
  target?: () => EventTarget;
  terminalNames: readonly string[];
  opened?: (series: Series) => void;
  until: (find: () => boolean, ms: number) => Promise<void>;
};

export const listedTerminalNames = (nodes: readonly RailNode[], terminals: readonly TerminalInfo[]): string[] =>
  terminalThings(nodes, terminals.filter((terminal) => terminal.running)).map((thing) => thing.label);

const key = (target: EventTarget, init: KeyboardEventInit) => target.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));

const field = () => document.querySelector<HTMLInputElement>(".switcher input");

const items = () => [...document.querySelectorAll<HTMLElement>(".switcher .app-combobox-item")];

const highlighted = () => document.querySelector<HTMLElement>(".switcher .app-combobox-item[data-highlighted]")?.dataset.value;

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

export const runSwitchWorkload = async ({ probe, sleep, random, until, terminalNames, opened, target: chordTarget = () => document.body }: Deps) => {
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

  opened?.(summarize(probe.samples().open, discard.open, probe.dropped().open - after.open, "open"));

  let last = { agent: "", terminal: "" };
  const marked: { step: number; value: string; kind: SwitchKind; at: number | null }[] = [];

  for (let step = 0; step < total; step += 1) {
    const wanted = step % 2 === 0 ? "agent" : "terminal";

    chord(chordTarget());
    await until(() => field() !== null && items().length > 0, 600);

    const input = field();

    const next = () => items().find((item) => kindOf(item.dataset.value ?? "") === wanted && item.dataset.value !== last[wanted] && !probe.shown(item.dataset.value ?? ""));

    if (input && wanted === "terminal") {
      input.value = terminalNames[(step >> 1) % terminalNames.length] ?? "";
      input.dispatchEvent(new Event("input", { bubbles: true }));
      await until(() => next() !== undefined, 600);
    }

    const target = next();

    if (input && target) {
      const value = target.dataset.value ?? "";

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
      probe.selected();
      marked.push({ step: step + 1, value, kind: wanted, at: probe.log().length > before ? before : null });
    } else {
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

  const switch_steps: SwitchStep[] = marked.map(({ at, ...step }) => {
    const { outcome, parts, painter, context } = (at === null ? undefined : entries[at]) ?? { outcome: "unmarked" as const, ...NO_LINE };

    return { ...step, outcome: outcome === "pending" ? "dropped" : outcome, parts, painter, context };
  });

  const unmarked = switch_steps.find((entry) => entry.outcome === "unmarked");

  if (unmarked) throw new Error(`switch step ${unmarked.step} onto ${unmarked.value} was never marked: the probe took no sample for it`);

  const samples = probe.samples();
  const dropped = probe.dropped();

  return {
    switcher_open: summarize(samples.open, discard.open, dropped.open - after.open, "open"),
    switch: summarize(samples.switch, discard.switch, dropped.switch - after.switch, "switch"),
    switch_steps,
    switch_parts: partsOf(switch_steps.slice(SWITCH_WARMUP)),
  };
};
