import { createMemo, For, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { Element } from "@contracts/extension/Element";
import type { Glyph } from "@contracts/extension/Glyph";
import type { ItemMark } from "@contracts/extension_board/ItemMark";
import type { Look } from "@contracts/extension_board/Look";
import type { Peek } from "@contracts/extension_board/Peek";
import type { Slot } from "@contracts/extension_board/Slot";
import type { Stage } from "@contracts/extension_board/Stage";
import type { Tally } from "@contracts/extension_board/Tally";
import { KeyChip } from "../keys/KeyChip";
import { shortcutLabel } from "../keys/chords";
import { Disclosure } from "../ui/Disclosure";
import { Checkbox } from "../ui/Checkbox";
import { createCutTitle } from "../ui/cutTitle";
import { Tip } from "../ui/Tip";
import { ToggleChoices } from "../ui/ToggleChoices";
import { copy } from "./copy";
import { icons } from "./icons";
import "./parts.css";

type Of<K extends Element["kind"]> = Extract<Element, { kind: K }>;

const STAGE_FILLS: Record<Exclude<Stage, "done">, string | undefined> = {
  todo: undefined, started: "M7 3.5A3.5 3.5 0 0 1 7 10.5Z", review: "M7 3.5A3.5 3.5 0 1 1 3.5 7H7Z",
};

export const StageGlyph = (props: { stage: Stage }): JSX.Element =>
  <svg class="panel-stage" data-stage={props.stage} viewBox="0 0 14 14" aria-hidden="true">
    {props.stage === "done"
      ? <><circle class="panel-stage-disc" cx="7" cy="7" r="6" /><path class="panel-stage-check" d="M4.5 7.2l1.7 1.7 3.3-3.6" /></>
      : <><circle class="panel-stage-ring" cx="7" cy="7" r="5.5" /><path class="panel-stage-fill" d={STAGE_FILLS[props.stage] ?? ""} /></>}
  </svg>;

const marks = {
  stage: mark => <StageGlyph stage={mark.stage} />,
  dot: mark => <span class="panel-dot" data-tone={mark.tone} aria-hidden="true" />,
  icon: mark => {
    const Icon = icons[mark.icon];

    return <Icon size={14} aria-hidden="true" />;
  },
} satisfies { [K in ItemMark["kind"]]: (mark: Extract<ItemMark, { kind: K }>) => JSX.Element };

export const drawMark = (mark: ItemMark): JSX.Element => {
  // SAFETY: `marks[kind]` takes exactly the ItemMark of that kind.
  const drawer = marks[mark.kind] as (mark: ItemMark) => JSX.Element;

  return drawer(mark);
};

const initials = (name: string): string => {
  const words = name.split(/\s+/u).filter(word => word !== "");

  return [words[0], words.length > 1 ? words.at(-1) : undefined].map(word => [...word ?? ""][0] ?? "").join("").toUpperCase();
};

const Cut = (props: { class: string; text: string }): JSX.Element => {
  const cut = createCutTitle(() => props.text);

  return <span class={props.class} dir="auto" {...cut.attrs()}>{props.text}</span>;
};

const looks = {
  id: (_look, text) => <span class="panel-id">{text}</span>,
  pill: (_look, text) => <span class="panel-pill" data-empty={text === "" ? "" : undefined}>{text}</span>,
  person: (look, text) => {
    const name = look.own ? copy.you : text === "" ? copy.nobody : text;

    return <Tip kind="changing" text={name}>{trigger => <span {...trigger()} class="panel-person" role="img" aria-label={name} data-own={look.own ? "" : undefined} data-none={text === "" && !look.own ? "" : undefined}>{look.own ? copy.you : text === "" ? copy.noInitial : initials(text)}</span>}</Tip>;
  },
  stage: (look, text) => <Tip kind="changing" text={text}>{trigger => <span {...trigger()} class="panel-slot-stage" role="img" aria-label={text}><StageGlyph stage={look.stage} /></span>}</Tip>,
  dot: (look, text) => text === "" ? <span /> : <Tip kind="changing" text={text}>{trigger => <span {...trigger()} class="panel-dot" role="img" aria-label={text} data-tone={look.tone} />}</Tip>,
} satisfies { [K in Look["kind"]]: (look: Extract<Look, { kind: K }>, text: string) => JSX.Element };

const drawLook = (look: Look, text: string): JSX.Element => {
  // SAFETY: `looks[kind]` takes exactly the Look of that kind.
  const draw = looks[look.kind] as (look: Look, text: string) => JSX.Element;

  return draw(look, text);
};

export const Slots = (props: { slots: readonly Slot[]; chip: (slot: Slot) => JSX.Element }): JSX.Element =>
  <For each={props.slots}>{slot => slot.look
    ? drawLook(slot.look, slot.text ?? "")
    : <><Show when={slot.text != null}><Cut class="panel-card-slot" text={slot.text ?? ""} /></Show>{props.chip(slot)}</>}</For>;

export const tracksOf = (slots: readonly Slot[]): string | undefined =>
  slots.some(slot => slot.look) ? slots.map(slot => `var(--slot-${slot.look?.kind ?? "text"})`).join(" ") : undefined;

export const Aside = (props: { tallies: readonly Tally[] }): JSX.Element =>
  <div class="panel-aside"><For each={props.tallies}>{tally => <p class="panel-tally"><b class="panel-tally-count">{tally.count}</b>{tally.label}</p>}</For></div>;

export const Header = (props: { element: Of<"header">; draw: (id: string) => JSX.Element }): JSX.Element => {
  const title = createCutTitle(() => props.element.title);

  return <header class="panel-header" data-lead={props.element.mark ? "" : undefined}>
    <Show when={props.element.mark}>{mark => <span class="panel-mark" aria-hidden="true">{mark()}</span>}</Show>
    <h2 class="panel-header-title" {...title.attrs()}>{props.element.title}</h2>
    <Show when={props.element.count != null}><span class="panel-header-note panel-header-count">{props.element.count}</span></Show>
    <Show when={props.element.note}>{note => <Cut class="panel-header-note" text={note()} />}</Show>
    {(props.element.start ?? []).map(props.draw)}
    <span class="panel-header-end">{(props.element.end ?? []).map(props.draw)}</span>
  </header>;
};

export const Segments = (props: { element: Of<"segments">; off?: boolean; press: (id: string) => void }): JSX.Element =>
  <ToggleChoices class="panel-segments" label={props.element.label} disabled={props.off ?? false} value={props.element.value === "" ? null : props.element.value} onValueChange={value => { if (value !== null && value !== props.element.value) props.press(value); }}
    choices={props.element.segments.map(segment => ({ value: segment.id, label: segment.label, class: "panel-segment", content: <>{segment.label}<Show when={segment.key}>{key => <span class="panel-segment-key"><KeyChip keys={shortcutLabel(key())} /></span>}</Show></> }))} />;

export const List = (props: { element: Of<"list">; rows: readonly { id: string; row: Of<"list-row"> }[]; chosen: string | undefined; menued: (menu: Of<"list-row">["menu"]) => boolean; choose: (id: string) => void; tick: (id: string) => void; chip: (slot: Slot) => JSX.Element }): JSX.Element => {
  const tracks = createMemo(() => {
    const first = props.rows[0]?.row;

    return [first?.tick ? "var(--slot-tick)" : "", "var(--slot-lead)", "minmax(0, 1fr)", tracksOf(first?.slots ?? []) ?? ""].filter(Boolean).join(" ");
  });

  return <ul class="panel-rows" aria-label={props.element.label} style={{ "grid-template-columns": tracks() }}>
    <For each={props.rows}>{({ id, row }) => <li class="panel-list-row" data-item={id} data-selected={props.chosen === id ? "" : undefined} data-menu={props.menued(row.menu) ? id : undefined}>
      <Show when={row.tick}>{tick => <Checkbox class="panel-row-tick" checked={tick().on} onCheckedChange={() => props.tick(id)}><span class="panel-unseen">{copy.tick(row.id ?? row.title)}</span></Checkbox>}</Show>
      <button type="button" class="panel-row-face" aria-current={props.chosen === id ? "true" : undefined} onFocus={() => props.choose(id)} onClick={() => props.choose(id)}>
        <span class="panel-id">{row.id}</span>
        <Cut class="panel-row-name" text={row.title} />
        <Slots slots={row.slots ?? []} chip={props.chip} />
      </button>
    </li>}</For>
  </ul>;
};

export const KeyHints = (props: { element: Of<"key-hints"> }): JSX.Element =>
  <p class="panel-hints"><For each={props.element.hints}>{hint => <span class="panel-hint"><For each={hint.keys}>{key => <span class="panel-key"><KeyChip keys={shortcutLabel(key)} /></span>}</For>{hint.label}</span>}</For></p>;

export const PeekCard = (props: { name: string; peek: Peek }): JSX.Element =>
  <aside class="panel-peek" aria-label={copy.peek}>
    <span class="panel-id">{props.peek.id}</span>
    <h3 class="panel-peek-title" dir="auto">{props.name}</h3>
    <dl class="panel-peek-facts"><For each={props.peek.facts}>{fact => <><dt>{fact.label}</dt><dd dir="auto">{fact.value}</dd></>}</For></dl>
  </aside>;

export const splitAround = (children: string[], waits: string[]): [string[], string[]] => {
  const tail = waits.length === 0 ? [] : children.slice(children.findLastIndex(child => waits.includes(child)) + 1);

  return [children.filter(child => !waits.includes(child) && !tail.includes(child)), tail];
};

const Outcomes = (props: { outcomes: readonly Glyph[] }) =>
  <span class="panel-ticks"><For each={props.outcomes}>{outcome => <span class="panel-tick" data-outcome={outcome} aria-hidden="true" />}</For></span>;

export const drawHistory = (element: Of<"history-fold">): JSX.Element => {
  const earlier = () => element.outcomes.slice(0, Math.max(0, element.outcomes.length - element.recent.length));

  return <div class="panel-history">
    <Disclosure class="panel-fold" label={element.summary}>
      <div class="panel-history-body">
        <Outcomes outcomes={element.outcomes} />
        <For each={element.recent}>{run => <p class="panel-run">{run}</p>}</For>
        <Show when={element.earlier > 0}>
          <Disclosure class="panel-fold" label={copy.showEarlier(element.earlier)}><Outcomes outcomes={earlier()} /></Disclosure>
        </Show>
      </div>
    </Disclosure>
  </div>;
};
