import { For, Show } from "solid-js";
import { Dynamic, type JSX } from "@solidjs/web";
import type { Element } from "@contracts/extension/Element";
import type { PathAt } from "@contracts/extension_board/PathAt";
import type { PathMark } from "@contracts/extension_board/PathMark";
import { useDisplayNow } from "../state/clock";
import { Collapsible } from "../ui/Collapsible";
import { Icon } from "../ink/Icon";
import { copy } from "./copy";
import { Linked } from "./controls";
import { icons } from "./icons";
import { foldOpen } from "./kept";

type Of<K extends Element["kind"]> = Extract<Element, { kind: K }>;

const MARK_ICONS = { done: "circle-check", now: "loader-circle", "now-yours": "message-circle-question", failed: "circle-x", next: "arrow-right", optional: "arrow-right" } as const;

export const Age = (props: { at: number }): JSX.Element => {
  const now = useDisplayNow(() => true);

  return <time class="panel-age" datetime={new Date(props.at).toISOString()}>{copy.age(props.at, now())}</time>;
};

export const MarkGlyph = (props: { mark: PathMark }): JSX.Element => {
  return <span class="panel-mark" data-mark={props.mark} role="img" aria-label={copy.marks[props.mark]}><Dynamic component={icons[MARK_ICONS[props.mark]]} size={16} aria-hidden="true" /></span>;
};

const when = (at: PathAt): JSX.Element =>
  at.kind === "time" ? <Age at={at.at} /> : <span class="panel-at">{at.kind === "now" ? copy.now : at.kind === "you" ? copy.you : at.name}</span>;

export const drawPath = (element: Of<"path">, id: string, press: (step: string) => void): JSX.Element =>
  <ol class="panel-path" aria-label={copy.path}>
    <For each={element.steps}>{(step, index) => <li class="panel-path-step" data-mark={step.mark}>
      <MarkGlyph mark={step.mark} />
      <Show when={step.action} fallback={<span class="panel-path-name">{step.name}</span>}>
        <button type="button" data-button="quiet" class="panel-path-name panel-path-press" onClick={() => press(`${id}#${index()}`)}>{step.name}</button>
      </Show>
      <Show when={step.link}>{link => <a class="panel-path-link" href={link().url}>{link().text}</a>}</Show>
      <Show when={step.at}>{at => when(at())}</Show>
      <Show when={step.mark === "optional" || step.note}><span class="panel-meta">{step.note ?? copy.optional}<Show when={step.note_link}>{" "}<Linked link={step.note_link} /></Show></span></Show>
    </li>}</For>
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
