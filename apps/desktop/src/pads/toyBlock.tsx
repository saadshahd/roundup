import "./toyBlock.css";
import { render } from "@solidjs/web";
import { animate, cubicBezier } from "motion";
import { createMemo, createSignal, For, Show, untrack } from "solid-js";
import { SegmentGroup } from "../ui/SegmentGroup";
import { Slider, SliderControl, SliderIndicator, SliderThumb, SliderTrack } from "@ui-sdk/solid/slider";
import { DeliveryLine } from "./blockSend";
import type { BlockSend, Delivery } from "./blockSend";
import { copy } from "./copy";
import { showUnreadable } from "./visualBlocks";
import type { VisualMount } from "./visualBlocks";

type Control = { name: string; unit: string; value: number | string; slider: { min: number; max: number; step: number } | null; choices: string[] };

type Model = "retry" | "limit" | "motion";

type Toy = { agent: string | null; model: Model; title: string; then: string | null; of: string; samples: number[]; controls: Control[] };

const MODELS: readonly Model[] = ["retry", "limit", "motion"];

const FIXED = new Set(["agent", "model", "title", "then", "samples", "of"]);

const NEEDS: Record<Model, readonly string[]> = { retry: ["attempts", "wait"], limit: ["limit"], motion: ["duration", "easing"] };

/** The curves of `tokens.css`, as the cubic-bezier points each Token names. */
const CURVES = { out: [0.32, 0.72, 0, 1], todo: [0.22, 1, 0.36, 1], pop: [0.34, 1.56, 0.64, 1], linear: null } satisfies Record<string, readonly [number, number, number, number] | null>;

const NUMBER = /^(-?\d+(?:\.\d+)?)\s*(.*)$/;

/** One `value | spec` line as a control: a slider for `min..max [step s]`, a choice for `a, b, c`. */
const controlOf = (name: string, value: string, spec: string): Control | { error: string } => {
  const range = /^(-?\d+(?:\.\d+)?)\.\.(-?\d+(?:\.\d+)?)(?:\s+step\s+(\d+(?:\.\d+)?))?$/.exec(spec);

  if (range) {
    const [min, max, step] = [Number(range[1]), Number(range[2]), range[3] === undefined ? 1 : Number(range[3])];
    const given = NUMBER.exec(value);

    if (!given || !(min < max) || step <= 0) return { error: copy.toyBadControl(name) };
    const number = Number(given[1]);

    if (number < min || number > max) return { error: copy.toyOutOfRange(name, min, max) };

    return { name, unit: given[2] ?? "", value: number, slider: { min, max, step }, choices: [] };
  }

  const choices = spec.split(",").map((choice) => choice.trim());

  if (choices.length < 2 || choices.includes("")) return { error: copy.toyBadControl(name) };

  if (!choices.includes(value)) return { error: copy.toyNotInList(name, value) };

  return { name, unit: "", value, slider: null, choices };
};

const readLines = (text: string): { lines: Map<string, string>; order: string[] } | { error: string } => {
  const lines = new Map<string, string>();
  const order: string[] = [];

  for (const line of text.split("\n")) {
    if (line.trim() === "") continue;
    const split = /^([a-z][a-z0-9_]*):\s*(.*?)\s*$/.exec(line);

    if (!split || split[1] === undefined || lines.has(split[1])) return { error: copy.toyBadLine(line) };
    lines.set(split[1], split[2] ?? "");
    order.push(split[1]);
  }

  return { lines, order };
};

const readControls = (lines: Map<string, string>, order: string[]): Map<string, Control> | { error: string } => {
  const named = new Map<string, Control>();

  for (const name of order) {
    if (FIXED.has(name)) continue;
    const raw = lines.get(name) ?? "";
    const [value = "", ...rest] = raw.split("|");
    const spec = rest.join("|").trim();

    if (rest.length === 0) {
      const given = NUMBER.exec(value.trim());

      named.set(name, { name, unit: given?.[2] ?? "", value: given ? Number(given[1]) : value.trim(), slider: null, choices: [] });
      continue;
    }

    const control = controlOf(name, value.trim(), spec);

    if ("error" in control) return control;
    named.set(name, control);
  }

  return named;
};

const modelError = (kind: (typeof MODELS)[number], lines: Map<string, string>, named: Map<string, Control>, samples: number[]): string | null => {
  const missing = NEEDS[kind].find((need) => !named.has(need));

  if (missing) return copy.toyMissing(missing);
  const word = (name: string) => String(named.get(name)?.value ?? "");

  if (kind === "motion" && !Object.keys(CURVES).includes(word("easing"))) return copy.toyNotInList("easing", word("easing"));

  if (kind === "retry" && named.has("backoff") && !["fixed", "double"].includes(word("backoff"))) return copy.toyNotInList("backoff", word("backoff"));

  if (kind === "limit" && (samples.length === 0 || samples.some((sample) => !Number.isFinite(sample)) || !lines.get("of"))) return copy.toyBadSamples;

  return null;
};

/** TY1: the block's text as a toy, or the first failure in words. */
export const readToy = (text: string): Toy | { error: string } => {
  const read = readLines(text);

  if ("error" in read) return read;
  const { lines, order } = read;
  const model = lines.get("model");
  const kind = MODELS.find((each) => each === model);

  if (!kind) return { error: copy.toyBadModel(model ?? "") };
  const named = readControls(lines, order);

  if ("error" in named) return named;
  const samples = (lines.get("samples") ?? "").split(",").map((sample) => sample.trim()).filter((sample) => sample !== "").map(Number);
  const error = modelError(kind, lines, named, samples);

  if (error) return { error };

  return { agent: lines.get("agent") || null, model: kind, title: lines.get("title") ?? "", then: lines.get("then") || null, of: lines.get("of") ?? "", samples, controls: [...named.values()] };
};

const millis = (control: Control) => (control.unit === "s" ? Number(control.value) * 1000 : Number(control.value));

const duration = (ms: number) => (ms < 1000 ? copy.toyMillis(Math.round(ms)) : copy.toySeconds((ms / 1000).toFixed(1)));

const curveOf = (name: string) => {
  const points = Object.entries(CURVES).find(([key]) => key === name)?.[1];

  return points ? cubicBezier(...points) : (progress: number) => progress;
};

/** TY2: the pure numbers of the `retry` model: the waits between tries and what the rule gives up after. */
export const retryOf = (attempts: number, wait: number, double: boolean, each: number) => {
  const waits = Array.from({ length: Math.max(attempts - 1, 0) }, (_, at) => (double ? wait * 2 ** at : wait));

  return { waits, total: waits.reduce((sum, next) => sum + next, 0) + each * attempts };
};

/** TY2: when a curve first passes 0.9, and how far past 1 it goes. */
export const motionOf = (easing: string, ms: number) => {
  const at = curveOf(easing);
  let peak = 1;
  let first = 1;

  for (let step = 1000; step >= 0; step--) {
    const value = at(step / 1000);

    peak = Math.max(peak, value);

    if (value >= 0.9) first = step / 1000;
  }

  return { ninety: first * ms, done: ms, overshoot: peak - 1 > 0.0005 ? Math.round((peak - 1) * 100) : 0, at };
};

let animator: typeof animate = animate;

/** Swaps what plays the ball; a test passes a spy. */
export const useToyAnimator = (next: typeof animate) => {
  animator = next;
};

const reducedMotion = () => window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;

const show = (control: Control) => `${control.value}${control.unit ? ` ${control.unit}` : ""}`;

/** TY1 to TY3: a `toy` block draws its controls and the consequence of the model; **Use these** goes through `send` (PK10). */
export const mountToy = (send: BlockSend): VisualMount => (host, { text }) => {
  const toy = readToy(text);

  host.classList.add("visual-toy");

  if ("error" in toy) return showUnreadable(host, text, toy.error);

  const [delivery, showDelivery] = createSignal<Delivery>({ kind: "idle" });
  const [values, setValues] = createSignal<Record<string, number | string>>(Object.fromEntries(toy.controls.map((control) => [control.name, control.value])));
  const read = (name: string) => toy.controls.find((control) => control.name === name);
  const number = (name: string) => Number(values()[name] ?? read(name)?.value ?? 0);

  const time = (name: string) => {
    const control = read(name);

    return control ? millis({ ...control, value: number(name) }) : 0;
  };

  const word = (name: string, fallback: string) => String(values()[name] ?? read(name)?.value ?? fallback);
  const retry = createMemo(() => retryOf(number("attempts"), time("wait"), word("backoff", "fixed") === "double", time("try")));
  const motion = createMemo(() => motionOf(word("easing", "linear"), time("duration")));
  const past = createMemo(() => toy.samples.filter((sample) => sample > number("limit")).length);

  const consequence = createMemo(() => {
    if (toy.model === "retry") return copy.toyRetry(number("attempts"), duration(retry().total), toy.then);

    if (toy.model === "limit") return copy.toyLimit(past(), toy.samples.length, toy.of, toy.then);
    const { ninety, done, overshoot } = motion();

    return copy.toyMotion(Math.round(ninety), Math.round(done), overshoot);
  });

  let ball: HTMLElement | undefined;
  let track: HTMLElement | undefined;

  const play = () => {
    if (toy.model !== "motion" || !ball) return;
    const far = Math.max((track?.clientWidth ?? 0) - ball.offsetWidth, 0);

    if (reducedMotion()) {
      ball.style.transform = `translateX(${far}px)`;

      return;
    }

    animator(ball, { x: [0, far] }, { duration: motion().done / 1000, ease: motion().at });
  };

  const fill = () => {
    const parts = toy.controls.map((control) => `${control.name} ${show({ ...control, value: values()[control.name] ?? control.value })}`);

    send(toy.agent, copy.toyFill(toy.title, parts.join(", "), untrack(consequence)), showDelivery);
  };

  const limit = read("limit")?.slider;
  const at = (sample: number) => (limit ? Math.min(Math.max(((sample - limit.min) / (limit.max - limit.min)) * 100, 0), 100) : 0);

  const path = createMemo(() => {
    const curve = motion().at;

    const points = Array.from({ length: 41 }, (_, step) => `${(step / 40) * 100} ${(1 - curve(step / 40)) * 60}`);

    return "M" + points.join(" ");
  });

  const dispose = render(() => (
    <div class="toy">
      <p class="toy-title">{toy.title}</p>
      <For each={toy.controls.filter((control) => control.slider || control.choices.length > 0)}>{(control) => (
        <div class="toy-control">
          <Show when={control.slider} fallback={
            <SegmentGroup label={control.name} segments={control.choices.map((choice) => ({ value: choice, label: choice }))} value={String(values()[control.name] ?? control.value)} onValueChange={(value) => { setValues({ ...values(), [control.name]: value }); }} />
          }>{(slider) => (
            <>
              <div class="toy-head">
                <span class="toy-name">{control.name}</span>
                <output class="toy-value">{show({ ...control, value: values()[control.name] ?? control.value })}</output>
              </div>
              <Slider
                value={Number(values()[control.name] ?? control.value)}
                min={slider().min}
                max={slider().max}
                step={slider().step}
                onValueChange={(value) => { setValues({ ...values(), [control.name]: Number(value) }); }}
                onValueCommit={() => { play(); }}
              >
                <SliderControl>
                  <SliderTrack>
                    <SliderIndicator />
                    <SliderThumb aria-label={control.name} />
                  </SliderTrack>
                </SliderControl>
              </Slider>
            </>
          )}</Show>
        </div>
      )}</For>
      <Show when={toy.model === "retry"}>
        <div class="toy-strip" aria-hidden="true">
          <For each={retry().waits}>{(wait) => (
            <>
              <span class="toy-try" />
              <span class="toy-wait" style={{ "flex-grow": String(wait) }} />
            </>
          )}</For>
          <span class="toy-try" />
        </div>
      </Show>
      <Show when={toy.model === "limit"}>
        <div class="toy-scale" aria-hidden="true">
          <For each={toy.samples}>{(sample) => <span class={["toy-dot", { "is-over": sample > number("limit") }]} style={{ left: `${at(sample)}%` }} />}</For>
          <span class="toy-limit" style={{ left: `${at(number("limit"))}%` }} />
        </div>
      </Show>
      <Show when={toy.model === "motion"}>
        <div class="toy-motion" aria-hidden="true">
          <svg class="toy-curve" viewBox="0 -30 100 120" preserveAspectRatio="none"><path d={path()} /></svg>
          <div class="toy-track" ref={(node: HTMLElement) => { track = node; }} onClick={play}>
            <span class="toy-ball" ref={(node: HTMLElement) => { ball = node; }} />
          </div>
        </div>
      </Show>
      <p class="toy-consequence" aria-live="polite">{consequence()}</p>
      <button type="button" class="toy-use" onClick={fill}>{copy.toyUse}</button>
      <DeliveryLine delivery={delivery()} />
    </div>
  ), host);

  return dispose;
};
