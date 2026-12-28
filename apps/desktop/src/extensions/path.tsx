import { createMemo, createSignal, For, Show, type Signal } from "solid-js";
import { Dynamic, type JSX } from "@solidjs/web";
import type { Element } from "@contracts/extension/Element";
import type { PathAt } from "@contracts/extension_board/PathAt";
import type { PathStep } from "@contracts/extension_board/PathStep";
import type { PathMark } from "@contracts/extension_board/PathMark";
import { useDisplayNow } from "../state/clock";
import { Collapsible } from "../ui/Collapsible";
import { Icon } from "../ink/Icon";
import { copy } from "./copy";
import { Linked } from "./controls";
import { icons } from "./icons";
import { foldOpen } from "./kept";

type Of<K extends Element["kind"]> = Extract<Element, { kind: K }>;

const MARK_ICONS = { done: "circle-check", now: "loader-circle", "now-yours": "message-circle-question", failed: "circle-x", next: "arrow-right", optional: "arrow-right", skipped: "circle-stop", added: "diff", "at-fault": "triangle-alert" } as const;

export const Age = (props: { at: number }): JSX.Element => {
  const now = useDisplayNow(() => true);

  return <time class="panel-age" datetime={new Date(props.at).toISOString()}>{copy.age(props.at, now())}</time>;
};

export const MarkGlyph = (props: { mark: PathMark }): JSX.Element => {
  return <span class="panel-mark" data-mark={props.mark} role="img" aria-label={copy.marks[props.mark]}><Dynamic component={icons[MARK_ICONS[props.mark]]} size={16} aria-hidden="true" /></span>;
};

const when = (at: PathAt): JSX.Element =>
  at.kind === "time" ? <Age at={at.at} /> : <span class="panel-at">{at.kind === "now" ? copy.now : at.kind === "you" ? copy.you : at.name}</span>;

type StepOpen = { said: boolean | undefined; open: boolean };

const stepStates = new Map<string, Signal<StepOpen>>();

const stepState = (key: string): Signal<StepOpen> => {
  const found = stepStates.get(key);

  if (found) return found;

  const [read, write] = createSignal<StepOpen>({ said: undefined, open: false });
  const made: Signal<StepOpen> = [read, write];

  stepStates.set(key, made);

  return made;
};

export type PathDraw = { key: string; press: (step: string) => void; children: (ids: readonly string[]) => JSX.Element; openFile: (path: string) => void };

const PathRow = (props: { step: PathStep; index: number; id: string; draw: PathDraw }): JSX.Element => {
  const slot = createMemo(() => stepState(`${props.draw.key}/${props.step.id ?? props.index}`));
  const state = (): StepOpen => slot()[0]();
  const setState = (next: StepOpen): void => { slot()[1](next); };

  const holds = () => (props.step.children ?? []).length > 0;
  const open = () => state().said === (props.step.open ?? undefined) ? state().open : props.step.open ?? state().open;
  const shown = () => holds() && ((props.step.show ?? "open") === "always" || open());
  const element = () => `${props.id}#${props.index}`;

  const openable = () => holds() && (props.step.show ?? "open") !== "always" && !props.step.action;
  const press = () => props.draw.press(element());

  const row = (): JSX.Element => <>
    <MarkGlyph mark={props.step.mark} />
    <Show when={openable()} fallback={<Show when={props.step.action || holds()} fallback={<span class="panel-path-name">{props.step.name}</span>}>
      <button type="button" data-button="quiet" class="panel-path-name panel-path-press" aria-expanded={holds() && (props.step.show ?? "open") !== "always" ? (open() ? "true" : "false") : undefined} onClick={() => { if (props.step.action) press(); }}>{props.step.name}</button>
    </Show>}>
      <Collapsible.Trigger data-button="quiet" class="word disclosure-trigger panel-path-name panel-path-press"><Icon name="right" />{props.step.name}</Collapsible.Trigger>
    </Show>
    <Show when={props.step.link}>{link => <a class="panel-path-link" href={link().url}>{link().text}</a>}</Show>
    <Show when={props.step.file}>{file => <button type="button" data-button="quiet" class="panel-path-link" onClick={() => props.draw.openFile(file().path)}>{file().text}</button>}</Show>
    <Show when={props.step.at}>{at => when(at())}</Show>
    <Show when={props.step.mark === "optional" || props.step.note}><span class="panel-meta">{props.step.note ?? copy.optional}<Show when={props.step.note_link}>{" "}<Linked link={props.step.note_link} /></Show></span></Show>
    <Show when={props.step.button}>{each => <button type="button" data-button="quiet" class="panel-path-button" onClick={press}>{each().label}</button>}</Show>
  </>;

  return <li data-open={open() ? "" : undefined}>
    <Show when={openable()} fallback={<div class="panel-path-step" data-mark={props.step.mark}>{row()}<Show when={shown()}><div class="panel-path-under">{props.draw.children(props.step.children ?? [])}</div></Show></div>}>
      <Collapsible.Root class="panel-path-step" data-mark={props.step.mark} open={open()} onOpenChange={next => setState({ said: props.step.open ?? undefined, open: next })}>
        {row()}
        <Collapsible.Content class="panel-path-under">{props.draw.children(props.step.children ?? [])}</Collapsible.Content>
      </Collapsible.Root>
    </Show>
  </li>;
};

export const drawPath = (element: Of<"path">, id: string, draw: PathDraw): JSX.Element =>
  <ol class="panel-path" aria-label={copy.path}>
    <For each={element.steps}>{(step, index) => <PathRow step={step} index={index()} id={id} draw={draw} />}</For>
  </ol>;

export const drawFacts = (element: Of<"facts">): JSX.Element =>
  <dl class="panel-facts" aria-label={copy.facts}>
    <For each={element.rows}>{row => <div class="panel-facts-row" data-shade={row.tone ?? undefined}>
      <dt class="panel-label">{row.label}<Show when={row.link}>{" "}<Linked link={row.link} /></Show></dt>
      <dd class="panel-value"><span class="panel-value-text">{row.value}</span><Show when={row.age !== undefined}><Age at={row.age ?? 0} /></Show></dd>
    </div>}</For>
  </dl>;

export const drawFold = (element: Of<"fold">, key: string, rows: () => JSX.Element): JSX.Element => {
  const [open, setOpen] = foldOpen(key);

  return <Collapsible.Root class="panel-fold-group" open={open()} onOpenChange={setOpen}>
    <Collapsible.Trigger data-button="quiet" class="word disclosure-trigger panel-fold-trigger"><Icon name="right" />{element.heading}<span class="panel-fold-count">{copy.foldCount(element.count)}</span></Collapsible.Trigger>
    <Collapsible.Content>{rows()}</Collapsible.Content>
  </Collapsible.Root>;
};
