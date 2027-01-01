import { createContext, createMemo, createSignal, For, Show, type Signal, useContext } from "solid-js";
import { Dynamic, type JSX } from "@solidjs/web";
import type { Element } from "@contracts/extension/Element";
import type { PathAt } from "@contracts/extension_board/PathAt";
import type { PathStep } from "@contracts/extension_board/PathStep";
import type { PathMark } from "@contracts/extension_board/PathMark";
import { useDisplayNow } from "../state/clock";
import { Collapsible } from "../ui/Collapsible";
import "../ui/Disclosure.css";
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

export const MarkGlyph = (props: { mark: PathMark; keeps?: PathMark | null | undefined; joined?: boolean }): JSX.Element => {
  const drawn = () => props.keeps ?? props.mark;

  return <span class="panel-path-mark" data-mark={props.mark} data-keeps={props.keeps ?? undefined} role="img" aria-label={copy.marks[props.mark]}>
    <Show when={props.joined} fallback={<Dynamic component={icons[MARK_ICONS[props.mark]]} size={16} aria-hidden="true" />}>
      <svg class="panel-path-ring" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
        <Show when={drawn() !== "done" && drawn() !== "skipped" && drawn() !== "added"}><circle cx="8" cy="8" r="3.25" fill={drawn() === "now" || drawn() === "at-fault" ? "currentColor" : "none"} stroke="currentColor" stroke-width="1.5" stroke-dasharray={drawn() === "optional" ? "3 2.5" : undefined} /></Show>
        <Show when={drawn() === "skipped"}><path d="M4.5 8h7" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" /></Show>
        <Show when={drawn() === "done"}><path d="M5 8.2l2.2 2.2L11 6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" /></Show>
        <Show when={drawn() === "added"}><path d="M4 8h8M8 4v8" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" /></Show>
      </svg>
    </Show>
  </span>;
};

const when = (at: PathAt): JSX.Element =>
  at.kind === "time" ? <Age at={at.at} /> : <span class="panel-at" data-you={at.kind === "you" ? "" : undefined}>{at.kind === "now" ? copy.now : at.kind === "you" ? copy.you : at.kind === "label" ? at.text : at.name}</span>;

const InPath = createContext(false);

export const bareProps = (element: Of<"input">): { placeholder?: string; "data-bare"?: string } => useContext(InPath) && element.action == null ? { placeholder: element.label, "data-bare": "" } : {};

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

const PathRow = (props: { step: PathStep; index: number; id: string; draw: PathDraw; joined: boolean }): JSX.Element => {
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
    <MarkGlyph mark={props.step.mark} keeps={props.step.keeps} joined={props.joined} />
    <Show when={openable()} fallback={<Show when={props.step.action} fallback={<span class="panel-path-name">{props.step.name}</span>}>
      <button type="button" data-button="quiet" class="panel-path-name panel-path-press" onClick={press}>{props.step.name}</button>
    </Show>}>
      <Collapsible.Trigger data-button="quiet" class="word disclosure-trigger panel-path-name panel-path-press"><Icon name="right" />{props.step.name}</Collapsible.Trigger>
    </Show>
    <Show when={props.step.link}>{link => <a class="panel-path-link" href={link().url}>{link().text}</a>}</Show>
    <Show when={props.step.file}>{file => <button type="button" data-button="quiet" class="panel-path-link" onClick={() => props.draw.openFile(file().path)}>{file().text}</button>}</Show>
    <Show when={props.step.at}>{at => when(at())}</Show>
    <Show when={props.step.mark === "optional" || props.step.note || props.step.button?.after === "note"}><span class="panel-meta">{props.step.note ?? copy.optional}<Show when={props.step.note_link}>{" "}<Linked link={props.step.note_link} /></Show><Show when={props.step.button?.after === "note" ? props.step.button : undefined}>{each => <>{copy.noteThen}<button type="button" data-button="quiet" class="panel-path-button" data-after="note" onClick={press}>{each().label}</button></>}</Show></span></Show>
    <Show when={props.step.button?.after === "note" ? undefined : props.step.button}>{each => <button type="button" data-button="quiet" class="panel-path-button" data-after={each().after} onClick={press}>{each().label}</button>}</Show>
  </>;

  return <li class="panel-path-item" data-joined={props.joined ? "" : undefined} data-mark={props.step.mark} data-open={open() ? "" : undefined}>
    <Show when={openable()} fallback={<div class="panel-path-step" data-mark={props.step.mark}>{row()}<Show when={shown()}><div class="panel-path-under" data-joined={props.joined ? "" : undefined}><InPath value={true}>{props.draw.children(props.step.children ?? [])}</InPath></div></Show></div>}>
      <Collapsible.Root class="panel-path-step" data-mark={props.step.mark} open={open()} onOpenChange={next => setState({ said: props.step.open ?? undefined, open: next })}>
        {row()}
        <Collapsible.Content class="panel-path-under" data-joined={props.joined ? "" : undefined}><InPath value={true}>{props.draw.children(props.step.children ?? [])}</InPath></Collapsible.Content>
      </Collapsible.Root>
    </Show>
  </li>;
};

export const drawPath = (element: Of<"path">, id: string, draw: PathDraw): JSX.Element =>
  <ol class="panel-path" aria-label={copy.path} data-joined={element.joined ? "" : undefined}>
    <For each={element.steps}>{(step, index) => <PathRow step={step} index={index()} id={id} draw={draw} joined={element.joined === true} />}</For>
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
