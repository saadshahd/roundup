import { KeyChip } from "../keys/KeyChip";
import { PANEL_KEYS } from "../keys/chords";
import "./styles.css";
import { createMessageToast } from "../ink/messageToast";
import { createEffect, createMemo, createSignal, For, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { Element } from "@contracts/extension/Element";
import type { Panel } from "@contracts/extension/Panel";
import type { RailNode } from "@contracts/agent/RailNode";
import { useConnectedProject } from "../state/connectedProject";
import { dirOf } from "../state/panels";
import { registerKeys } from "../keys/registry";
import { BusyButton } from "../ui/BusyButton";
import { Disclosure } from "../ui/Disclosure";
import { IconButton } from "../ui/IconButton";
import { Listbox, ListboxItem } from "../ui/Listbox";
import { choiceIcon, icons, stepState } from "./icons";
import { EmptyState } from "../ink/EmptyState";
import { Field } from "../ui/Field";
import type { Glyph } from "@contracts/extension/Glyph";
import type { Shade } from "@contracts/extension/Shade";
import { plainFailure } from "../app/refusalCopy";
import { Tip } from "../ui/Tip";
import { writeText } from "../app/clipboard";
import type { AppSeam } from "../app/seam";
import { copy } from "./copy";
import { extensionLabel } from "./label";
import { isDown } from "./down";
import { drawStatechart } from "./Statechart";
import { Board } from "./Board";
import { restore, snapshot } from "./keep";
import { drawProgress, drawSelect, drawText, drawToggle, TextArea, type Sending } from "./controls";
import { Header, KeyHints, List, PeekCard, Segments, Slots, tracksOf } from "./parts";
import { PanelMenu, panelMenu } from "./PanelMenu";
import { drawFacts, drawFold, drawPath, Age, MarkGlyph } from "./path";
import { narrowShows } from "./kept";
import { PanelSheet, createSheet, type Pane } from "./PanelSheet";
import { itemWalk } from "./itemWalk";
import { createQueuedPress, withLiveButton } from "./queued";
import type { Slot } from "@contracts/extension_board/Slot";
import type { MenuItem } from "@contracts/extension_board/MenuItem";
import type { PanelAction } from "@contracts/extension/PanelAction";

type Context = { copy: (text: string) => void; panel: Panel; render: string; dir: string; down: boolean; focused: boolean; spent: boolean; chosen: string | undefined; choose: (id: string) => void; forget: () => void; click: (element: string, inputs?: Record<string, string>) => Promise<void>; sheet: (id: string) => void; ask: (item: string) => void; answer: (todo: number, choice: string) => void; open: (agent: string) => void; openFile: (path: string) => void; draft: (id: string) => string | undefined; type: (id: string, value: string) => void; later: (id: string) => void; pending: () => boolean; edited: () => void };

const draw = (id: string, context: Context): JSX.Element => {
  const element = context.panel.elements[id];

  return element ? drawn(element, id, context) : null;
};

const drawAll = (ids: readonly string[], context: Context): JSX.Element => ids.map(id => draw(id, context));

type Of<K extends Element["kind"]> = Extract<Element, { kind: K }>;

const nothing = (): JSX.Element => null;

const NEEDS = ["waiting", "fault"];

const FINISHED = ["quiet", "pass"];

const toneOf = (context: Context, id: string): string | undefined => {
  const element = context.panel.elements[id];

  return element?.kind === "wait-row" ? element.tone ?? undefined : undefined;
};

const gapBefore = (waits: readonly string[], index: number, context: Context): boolean => {
  if (index === 0) return false;

  const before = toneOf(context, waits[index - 1] ?? "");
  const here = toneOf(context, waits[index] ?? "");
  const needs = (tone: string | undefined) => tone !== undefined && NEEDS.includes(tone);
  const finished = (tone: string | undefined) => tone !== undefined && FINISHED.includes(tone);

  return (needs(before) && !needs(here)) || (finished(here) && !finished(before));
};

const PanelInput = (props: { element: Of<"input">; id: string; context: Context }) =>
  <Field.Root class="panel-control">
    <Field.Label>{props.element.label}</Field.Label>
    <Field.Input class="panel-field" type="text" data-mono={props.element.mono ? "" : undefined} value={props.context.draft(props.id) ?? props.element.value ?? ""} disabled={props.context.down} onValueChange={value => props.context.type(props.id, value)} onBlur={() => { const typed = props.context.draft(props.id);

 if (props.element.action == null || typed === undefined || off(props.context)) return; props.context.forget(); props.context.edited(); act(props.element.action, props.id, props.context, { [props.element.name]: typed }); }} />
  </Field.Root>;

const AddField = (props: { input: Of<"input">; button: Of<"button">; id: string; context: Context }) => {
  const [typed, setTyped] = createSignal("");

  const add = () => {
    const title = typed().trim();

    if (title === "" || off(props.context)) return;

    press(props.button, props.id, props.context, { [props.input.name]: title });
    setTyped("");
  };

  return <Field.Root class="panel-add">
    <Field.Input class="field-bare" type="text" value={typed()} placeholder={props.input.label} aria-label={props.input.label} disabled={props.context.down} onValueChange={setTyped} onKeyDown={event => { if (event.key === "Enter") { event.preventDefault(); add(); } }} />
    <button type="button" class="panel-add-key" aria-label={props.button.label} aria-disabled={off(props.context) ? "true" : undefined} onClick={add}><KeyChip keys={PANEL_KEYS.add} /></button>
  </Field.Root>;
};

const drawOthers = (ids: readonly string[], context: Context): JSX.Element => ids.map((id, index) => {
  const element = context.panel.elements[id];
  const next = ids[index + 1];
  const button = next === undefined ? undefined : context.panel.elements[next];

  if (element?.kind === "input" && button?.kind === "button") return <AddField input={element} button={button} id={next ?? ""} context={context} />;

  const previous = context.panel.elements[ids[index - 1] ?? ""];

  return element?.kind === "button" && previous?.kind === "input" ? null : draw(id, context);
});

const EMPTY_KINDS = ["heading", "text"];

const emptyHeading = (panel: Context["panel"], bare: readonly string[]) => {
  const own = panel.elements.empty;

  return own?.kind === "heading" ? own : bare.map(id => panel.elements[id]).find(each => each?.kind === "heading");
};

const unpicked = (drawn: JSX.Element, waits: number): JSX.Element => drawn ?? (waits > 0 ? <p class="panel-empty">{copy.pickTodo}</p> : null);

const drawStack = (element: Of<"stack">, _id: string, context: Context): JSX.Element => {
  const kindOf = (id: string) => context.panel.elements[id]?.kind;
  const waits = element.children.filter(child => kindOf(child) === "wait-row" || kindOf(child) === "fold");
  const tail = waits.length === 0 ? [] : element.children.slice(element.children.findLastIndex(child => waits.includes(child)) + 1);
  const others = element.children.filter(child => !waits.includes(child) && !tail.includes(child));
  const folded = waits.some(id => kindOf(id) === "fold");
  const [shows, setShows] = narrowShows(context.dir);

  const open = () => {
    const chosen = context.chosen === undefined ? undefined : context.panel.elements[context.chosen];

    return chosen?.kind === "wait-row" ? chosen : undefined;
  };

  const detail = () => {
    const wait = open();

    return wait ? drawDetail(wait.children, context) : null;
  };

  const bare = others.filter(id => kindOf(id) === "heading" || kindOf(id) === "text");
  const empty = waits.length === 0 && bare.length > 0 && bare.some(id => kindOf(id) === "heading") && others.every((id, index) => EMPTY_KINDS.includes(kindOf(id) ?? "") || kindOf(id) === "input" || (kindOf(id) === "button" && kindOf(others[index - 1] ?? "") === "input"));

  const rows = waits.map((id, index) => ({ id, gap: gapBefore(waits, index, context) }));

  const runs = rows.reduce<{ id: string; fold?: Of<"fold">; rows: typeof rows }[]>((all, entry) => {
    const row = context.panel.elements[entry.id];

    const last = all[all.length - 1];

    if (row?.kind === "fold") all.push({ id: entry.id, fold: row, rows: [] });
    else if (last && !last.fold) last.rows.push(entry);
    else all.push({ id: entry.id, rows: [entry] });

    return all;
  }, []);

  const listbox = (label: string, children: () => JSX.Element): JSX.Element =>
    <Listbox class="panel-waits" label={label} disabled={context.down} value={context.chosen} onValueChange={context.choose} onPick={() => setShows("detail")}>{children()}</Listbox>;

  const emptyState = () => {
    const heading = emptyHeading(context.panel, bare);
    const line = bare.map(id => context.panel.elements[id]).find(each => each?.kind === "text");

    return <EmptyState art="sitting-reading" {...{ title: heading?.kind === "heading" ? heading.text : "" }} {...(line?.kind === "text" ? { line: line.text } : {})} />;
  };

  const tracked = (id: string) => {
    const row = context.panel.elements[id];

    return row?.kind === "wait-row" && Boolean(row.track);
  };

  const columns = empty || waits.some(tracked);

  return <div class="panel-stack">
    {columns ? null : drawOthers(others, context)}
    <Show when={waits.length > 0 || empty}>
      <div class="panel-split" data-columns={columns ? "" : undefined} data-folds={folded ? "" : undefined} data-showing={folded ? shows() : undefined}>
        <div class="panel-list">
        {columns ? drawOthers(empty ? others.filter(id => !bare.includes(id)) : others, context) : null}
        {empty ? emptyState() : null}
        <Show when={waits.length > 0}><For each={runs}>{run => run.fold
          ? drawFoldOf(run.fold, run.id, context, (label, children) => listbox(label, children))
          : listbox(copy.waits, () => <For each={run.rows}>{({ id, gap }) => { const row = context.panel.elements[id];

 return row?.kind === "wait-row" ? drawWait(row, id, context, gap) : null; }}</For>)}</For></Show>{drawOthers(tail, context)}
        </div>
        <div class="panel-detail" data-columns={columns ? "" : undefined}>{folded ? <button type="button" data-button="quiet" class="panel-back" onClick={() => setShows("list")}>{copy.back}</button> : null}{unpicked(detail(), waits.length)}</div>
      </div>
    </Show>
  </div>;
};

const find = (list: readonly MenuItem[], id: string): Extract<MenuItem, { kind: "action" }> | undefined => {
  for (const item of list) {
    const found = item.kind === "action" ? (item.id === id ? item : undefined) : item.kind === "submenu" ? find(item.items, id) : undefined;

    if (found) return found;
  }

  return undefined;
};

const NUMBERED = /^(#\d+)\s+(.*)$/;

const numbered = (title: string): JSX.Element => {
  const split = NUMBERED.exec(title);

  return split ? <><span class="panel-meta">{split[1]}</span> {split[2]}</> : title;
};

const Ticks = (props: { track: Of<"step-track"> }) =>
  <span class="panel-mini" data-turn={props.track.tone ?? undefined}>
    <For each={props.track.steps}>{(_step, index) => <span class="panel-mini-tick" data-state={tickState(index(), props.track)} />}</For>
  </span>;

const chipOf = (name: string | null | undefined, context: Context) => {
  const named = name ? context.panel.elements[name] : undefined;

  return named?.kind === "chip" ? named : undefined;
};

const drawTrackedWait = (element: Of<"wait-row">, id: string, track: Of<"step-track">, context: Context, gap: boolean): JSX.Element => {
  const chip = chipOf(element.chip, context);
  const split = NUMBERED.exec(element.title);

  return <ListboxItem class="panel-wait" value={id} data-tracked="" data-tone={element.tone ?? undefined} data-gap={gap ? "" : undefined} data-menu={menued(element.menu) ? id : undefined}>
    <span class="panel-wait-number">{split ? split[1]?.slice(1) : ""}</span>
    <span class="panel-wait-title" dir="auto">{element.mark ? <MarkGlyph mark={element.mark} /> : null}{split ? split[2] : element.title}</span>
    {chip ? <span class="panel-wait-words" data-tone={chip.tone}>{chip.text}</span> : <Ticks track={track} />}
    <Show when={saysAnything(element)}><WaitSaid element={element} /></Show>
  </ListboxItem>;
};

const menued = (menu: readonly MenuItem[] | null | undefined): boolean => menu !== undefined && menu !== null && menu.length > 0;

const saysAnything = (element: Of<"wait-row">): boolean => Boolean(element.sentence || element.holder || element.age !== undefined);

const WaitSaid = (props: { element: Of<"wait-row"> }): JSX.Element => <span class="panel-wait-said">
  <Show when={props.element.sentence}><span class="panel-wait-sentence" dir="auto">{props.element.sentence}</span></Show>
  <Show when={props.element.holder}><span class="panel-meta">{props.element.holder}</span></Show>
  <Show when={props.element.age !== undefined}><Age at={props.element.age ?? 0} /></Show>
</span>;

const waitLead = (element: Of<"wait-row">): JSX.Element => {
  const Icon = element.icon ? icons[element.icon] : undefined;

  return element.mark ? <MarkGlyph mark={element.mark} /> : Icon ? <span class="panel-icon" data-tone={element.tone ?? undefined}><Icon size={16} aria-hidden="true" /></span> : null;
};

const drawWait = (element: Of<"wait-row">, id: string, context: Context, gap = false): JSX.Element => {
  const chip = chipOf(element.chip, context);
  const tracked = element.track ? context.panel.elements[element.track] : undefined;

  if (tracked?.kind === "step-track") return drawTrackedWait(element, id, tracked, context, gap);

  return <ListboxItem class="panel-wait" value={id} data-said={saysAnything(element) ? "" : undefined} data-bare={element.icon || element.mark ? undefined : ""} data-mark={element.mark ?? undefined} data-gap={gap ? "" : undefined} data-menu={menued(element.menu) ? id : undefined}>
    {waitLead(element)}
    <span class="panel-wait-title">{numbered(element.title)}<Show when={element.second}><span class="panel-wait-second">{element.second}</span></Show></span>
    {chip ? <span class="panel-chip" data-tone={chip.tone}>{chip.text}</span> : null}
    <Show when={element.count !== undefined}><span class="panel-wait-count">{element.count}</span></Show>
    <Show when={saysAnything(element)}><WaitSaid element={element} /></Show>
  </ListboxItem>;
};

const drawFoldOf = (element: Of<"fold">, id: string, context: Context, listbox: (label: string, children: () => JSX.Element) => JSX.Element): JSX.Element =>
  drawFold(element, `${context.dir}/${id}`, () => listbox(element.heading, () => <For each={element.children}>{child => {
    const row = context.panel.elements[child];

    return row?.kind === "wait-row" ? drawWait(row, child, context) : null;
  }}</For>));

const drawSplit = (element: Of<"split">, id: string, context: Context): JSX.Element => {
  const [shows, setShows] = narrowShows(`${context.dir}/${id}`);

  return <div class="panel-stack"><div class="panel-split" data-columns="" data-folds="" data-showing={shows()}>
    <div class="panel-list" onClick={() => setShows("detail")}>{drawAll(element.left, context)}</div>
    <div class="panel-detail"><button type="button" data-button="quiet" class="panel-back" onClick={() => setShows("list")}>{copy.back}</button>{drawAll(element.right, context)}</div>
  </div></div>;
};

const pressStep = (element: Of<"path">, context: Context) => (step: string): void => {
  const found = element.steps[Number(step.slice(step.lastIndexOf("#") + 1))];
  const action = found?.action ?? found?.button?.action;

  if (action) act(action, step, context);
};

const drawChip = (slot: Slot, context: Context): JSX.Element =>
  <Show when={chipOf(slot.chip, context)}>{chip => <span class="panel-chip" data-tone={chip().tone}>{chip().text}</span>}</Show>;

const drawCard = (element: Of<"card">, id: string, context: Context): JSX.Element =>
  <button type="button" class="panel-card" data-item={id} data-selected={context.chosen === id ? "" : undefined} aria-current={context.chosen === id ? "true" : undefined} data-menu={menued(element.menu) ? id : undefined} onFocus={() => context.choose(id)} onClick={() => context.choose(id)}>
    <span class="panel-card-title" dir="auto">{element.title}</span>
    <span class="panel-card-slots" data-looks={tracksOf(element.slots) ? "" : undefined} style={{ "grid-template-columns": tracksOf(element.slots) }}>
      <Slots slots={element.slots} chip={slot => drawChip(slot, context)} />
    </span>
  </button>;

const drawColumns = (element: Of<"columns">, id: string, context: Context): JSX.Element =>
  <Board columns={element.columns} aside={element.aside ?? []} render={context.render} draggable={element.drop != null && !off(context)} draw={card => draw(card, context)} onDrop={(card, column) => { if (element.drop) act(element.drop, id, context, { card, column }); }} />;

const tickWith = <T,>(id: string | undefined, now: T | undefined, contextOf: (now: T) => Context) => {
  if (id !== undefined && now) tick(id, contextOf(now));
};

const peekOf = (element: Of<"card"> | Of<"list-row"> | undefined) => element?.peek ? { name: element.title, peek: element.peek } : undefined;

const drawHeader = (element: Of<"header">, _id: string, context: Context): JSX.Element =>
  <Header element={element} draw={id => {
    const child = context.panel.elements[id];

    return child?.kind === "button" ? drawQuiet(child, id, context) : draw(id, context);
  }} />;

const sendingOf = (element: Of<"select"> | Of<"toggle"> | Of<"text-area">, id: string, context: Context): Sending => ({
  get off() { return off(context); },
  send: inputs => { context.forget(); act(element.action, id, context, inputs); },
  draft: context.draft,
  type: context.type,
});

const drawSegments = (element: Of<"segments">, _id: string, context: Context): JSX.Element =>
  <Segments element={element} off={element.off === true || off(context)} press={id => turn(element, id, context)} />;

const rowsOf = (ids: readonly string[], elements: Panel["elements"]) => ids.flatMap(id => {
  const row = elements[id];

  return row?.kind === "list-row" ? [{ id, row }] : [];
});

const drawList = (element: Of<"list">, _id: string, context: Context): JSX.Element =>
  <List element={element} rows={rowsOf(element.children, context.panel.elements)} chosen={context.chosen} menued={menued}
    choose={context.choose} tick={id => tick(id, context)} chip={slot => drawChip(slot, context)} />;

const drawLead = (element: Of<"heading">): JSX.Element =>
  element.tone ? <h2 class="panel-lead" data-shade={element.tone}>{element.text}</h2> : <h2 class="panel-title">{numbered(element.text)}</h2>;

const drawSentence = (element: Of<"sentence">, _id: string, context: Context): JSX.Element =>
  <p class="panel-sentence" data-file={element.parts[0]?.mono ? "" : undefined}>
    <For each={element.parts}>{part => part.link
      ? <button type="button" class="panel-link" onClick={() => context.choose(part.link ?? "")}>{part.text}</button>
      : <span data-shade={part.tone ?? undefined} data-mono={part.mono ? "" : undefined}>{part.text}</span>}</For>
  </p>;

const drawRow = (element: Of<"row">, _id: string, context: Context): JSX.Element => {
  const named = element.chip ? context.panel.elements[element.chip] : undefined;
  const chip = named?.kind === "chip" ? named : undefined;

  return <div class="panel-row"><span class="panel-row-title">{element.title}</span>{chip ? <span class="panel-chip" data-tone={chip.tone}>{chip.text}</span> : null}{element.since ? <span class="panel-since">{element.since}</span> : null}{drawAll(element.children, context)}</div>;
};

const asking = (element: Of<"button">): boolean => element.action.name === "ask" || element.action.name === "answer";

const act = (action: PanelAction, id: string, context: Context, inputs?: Record<string, string>): void => {
  if (action.sheet) {
    if (!context.down) context.sheet(action.sheet);

    return;
  }

  if (action.open) {
    context.open(action.open.agent);

    return;
  }

  if (action.answer) {
    context.answer(action.answer.todo, action.answer.choice);

    return;
  }

  if (action.name === "ask" || action.name === "answer") {
    if (action.ask) context.ask(action.ask.item);

    return;
  }

  if (!off(context)) void context.click(id, inputs);
};

const turn = (element: Of<"segments">, id: string, context: Context): void => {
  const segment = element.segments.find(each => each.id === id);

  if (!segment || id === element.value || element.off === true || off(context)) return;

  context.forget();
  act(segment.action, id, context);
};

const tick = (id: string, context: Context): void => {
  const row = context.panel.elements[id];

  if (row?.kind !== "list-row" || !row.tick) return;

  context.choose(id);
  act(row.tick.action, id, context);
};

const keyed = (key: string, items: readonly MenuItem[], context: Context): (() => void) | undefined => {
  for (const [id, element] of Object.entries(context.panel.elements)) {
    if (element.kind === "button" && element.key === key) return () => press(element, id, context);

    if (element.kind !== "segments") continue;

    const own = element.key === key ? element.segments[(element.segments.findIndex(each => each.id === element.value) + 1) % element.segments.length] : element.segments.find(each => each.key === key);

    if (own) return () => turn(element, own.id, context);
  }

  const item = items.find(each => each.kind === "action" && each.key === key);

  return item?.kind === "action" ? () => act(item.action, item.id, context) : undefined;
};

const childrenOf = (element: Panel["elements"][string]): readonly string[] => {
  if (element.kind === "path") return element.steps.flatMap(step => step.children ?? []);

  if (element.kind === "split") return [...element.left, ...element.right];

  return "children" in element ? element.children : [];
};

const parentsOf = (elements: Panel["elements"]): Map<string, string> =>
  new Map(Object.entries(elements).flatMap(([id, element]) => childrenOf(element).map(child => [child, id] as const)));

const addInputs = (elements: Panel["elements"]): Set<string> => new Set(Object.values(elements).flatMap(element => {
  const ids = element.kind === "stack" ? element.children : [];

  return ids.filter((id, index) => elements[id]?.kind === "input" && elements[ids[index + 1] ?? ""]?.kind === "button");
}));

const lineage = (id: string, parents: Map<string, string>): string[] => {
  const line: string[] = [];

  for (let at: string | undefined = id; at !== undefined; at = parents.get(at)) line.push(at);

  return line;
};

const depthShared = (input: string, button: string, parents: Map<string, string>): number => {
  const above = lineage(button, parents);
  const shared = lineage(input, parents).find(id => above.includes(id));

  return shared === undefined ? 0 : above.length - above.indexOf(shared);
};

const inputFields = (context: Context, button: string | undefined): [string, string][] => {
  const { elements } = context.panel;
  const parents = parentsOf(elements);
  const adds = addInputs(elements);
  const best = new Map<string, { score: number; value: string }>();

  for (const [id, element] of Object.entries(elements)) {
    if (element.kind !== "input" || adds.has(id)) continue;

    const score = button === undefined ? 0 : depthShared(id, button, parents);
    const prior = best.get(element.name);

    if (prior === undefined || score > prior.score) best.set(element.name, { score, value: context.draft(id) ?? element.value ?? "" });
  }

  return [...best].map(([name, { value }]) => [name, value]);
};

const fieldsOf = (context: Context, button?: string) => Object.fromEntries([...inputFields(context, button), ...Object.entries(context.panel.elements).flatMap(([id, element]) => {
  if (element.kind === "select") return [[element.name, element.value ?? ""]];

  if (element.kind === "toggle") return [[element.name, String(element.on)]];

  if (element.kind === "text-area") return [[element.name, context.draft(id) ?? element.value ?? ""]];

  return [];
})]);

const press = (element: Of<"button">, id: string, context: Context, inputs?: Record<string, string>): void => {
  const fields = fieldsOf(context, id);

  act(element.action, id, context, Object.keys(fields).length === 0 && inputs === undefined ? undefined : { ...fields, ...inputs });
};

const off = (context: Context): boolean => context.down || context.spent;

const opens = (element: Of<"button">): boolean => element.action.open != null;

const sheets = (element: Of<"button">): boolean => element.action.sheet != null;

const blocked = (element: Of<"button">, context: Context): boolean => element.off === true || (sheets(element) ? context.down : opens(element) ? false : off(context));

const drawRowButton = (element: Of<"button">, row: NonNullable<Of<"button">["row"]>, id: string, context: Context): JSX.Element =>
  <button type="button" data-button="quiet" class="panel-row-button" data-selected={row.selected ? "" : undefined} aria-pressed={row.selected ? "true" : undefined} aria-disabled={blocked(element, context) && !context.pending() ? "true" : undefined} onClick={() => blocked(element, context) ? context.later(id) : press(element, id, context)}>
    <span class="panel-row-label">{element.label}<Show when={row.side}>{side => <span class="panel-row-side">{side()}</span>}</Show></span>
    <Show when={row.note}>{note => <span class="panel-meta panel-row-note">{note()}</span>}</Show>
  </button>;

const drawButton = (element: Of<"button">, id: string, context: Context): JSX.Element =>
  element.row ? drawRowButton(element, element.row, id, context) : <BusyButton kind={element.main === true ? "primary" : "quiet"} busyLabel={copy.sending} aria-label={element.label === "↑" || element.label === "↓" ? (element.label === "↑" ? copy.moveUp : copy.moveDown) : undefined} aria-disabled={blocked(element, context) && !context.pending() ? "true" : undefined} onClick={() => blocked(element, context) ? context.later(id) : press(element, id, context)}>{element.label}</BusyButton>;

const drawQuiet = (element: Of<"button">, id: string, context: Context): JSX.Element => {
  const Icon = element.icon ? icons[element.icon] : undefined;

  if (!Icon) return drawButton(element, id, context);

  const disabled = () => !asking(element) && blocked(element, context);

  return <IconButton class="panel-quiet" aria-label={element.label} aria-disabled={disabled() ? "true" : undefined} onClick={() => press(element, id, context)}>
    <Icon size={16} aria-hidden="true" />
  </IconButton>;
};

const drawDefault = (element: Of<"button">, id: string, context: Context): JSX.Element =>
  <BusyButton kind="primary" class="panel-default" busyLabel={copy.sending} aria-disabled={blocked(element, context) && !context.pending() ? "true" : undefined} onClick={() => blocked(element, context) ? context.later(id) : press(element, id, context)}>
    {element.label}
  </BusyButton>;

const shadeTone = (shade: Shade | null | undefined) => shade === "amber" ? "waiting" : shade === "red" ? "fault" : shade === "green" ? "pass" : "neutral";

const GLYPHS: Record<Exclude<Glyph, "none">, { icon: "circle-check" | "circle-x" | "contrast"; tone: string }> = {
  pass: { icon: "circle-check", tone: "pass" }, fail: { icon: "circle-x", tone: "fail" }, partial: { icon: "contrast", tone: "partial" },
};

const GlyphMark = (props: { glyph: Glyph }) => {
  const mark = () => props.glyph === "none" ? undefined : GLYPHS[props.glyph];

  return <Show when={mark()} fallback={<span class="panel-glyph" aria-hidden="true" />}>{found => {
    const Icon = icons[found().icon];

    return <span class="panel-glyph" data-tone={found().tone} aria-hidden="true"><Icon size={16} aria-hidden="true" /></span>;
  }}</Show>;
};

const tickState = (index: number, element: Of<"step-track">): "skipped" | "now" | "past" | "later" =>
  element.skipped?.includes(index) ? "skipped" : stepState(index, element.at, element.passed);

const drawStepTrack = (element: Of<"step-track">, _id: string, context: Context): JSX.Element =>
  <div class="panel-steps" data-turn={element.tone ?? undefined}>
    <ol class="panel-step-list">
      <For each={element.steps}>{(step, index) => <li class="panel-step" data-state={tickState(index(), element)}>
        <Show when={element.actions?.[index()]?.open?.agent} fallback={<span class="panel-step-words">{step}</span>}>{agent => <button type="button" data-button="quiet" class="panel-step-open panel-step-words" aria-current={index() === element.at ? "step" : undefined} onClick={() => context.open(agent())}>{step}</button>}</Show>
        <Show when={index() === element.at && element.label}> <i class="panel-step-words panel-turn">{element.label}</i></Show>
      </li>}</For>
    </ol>
  </div>;

const drawDecision = (element: Of<"decision-head">): JSX.Element => {
  const Icon = icons["message-circle-question"];

  return <div class="panel-decision">
    <span class="panel-icon"><Icon size={16} aria-hidden="true" /></span>
    <div class="panel-decision-text">
      <p class="panel-question">{element.question}</p>
      <Show when={element.reason}><p class="panel-meta">{element.reason}</p></Show>
    </div>
  </div>;
};

const drawFact = (element: Of<"fact-row">): JSX.Element => {
  const Icon = icons[element.icon];

  return <div class="panel-fact" data-tone={shadeTone(element.tone)}>
    <span class="panel-icon"><Icon size={16} aria-hidden="true" /></span>
    <span class="panel-label">{element.label}</span>
    <span class="panel-value"><GlyphMark glyph={element.glyph} /><span class="panel-value-text" data-mono={element.mono ? "" : undefined}>{element.value}</span><Show when={element.note}><span class="panel-meta">{element.note}</span></Show></span>
  </div>;
};

const drawChoice = (element: Of<"choice-row">): JSX.Element => {
  const Icon = icons[choiceIcon(element.run)];

  return <div class="panel-choice">
    <span class="panel-icon"><Icon size={16} aria-hidden="true" /></span>
    <span class="panel-choice-title">{element.title}</span>
    <Show when={element.pick}><span class="panel-chip" data-tone="neutral">{element.pick}</span></Show>
    <Show when={element.beat}><span class="panel-meta">{copy.beat(element.beat ?? "")}</span></Show>
  </div>;
};

const drawError = (element: Of<"error-excerpt">): JSX.Element => {
  const Icon = icons["triangle-alert"];

  return <div class="panel-error">
    <span class="panel-icon"><Icon size={16} aria-hidden="true" /></span>
    <div class="panel-error-text">
      <p class="panel-error-first">{element.first}</p>
      <Show when={element.hidden > 0}>
        <Disclosure class="panel-fold" label={copy.moreLines(element.hidden, element.full.length)}><pre class="panel-error-full">{element.full}</pre></Disclosure>
      </Show>
    </div>
  </div>;
};

const Outcomes = (props: { outcomes: readonly Glyph[] }) =>
  <span class="panel-ticks"><For each={props.outcomes}>{outcome => <span class="panel-tick" data-outcome={outcome} aria-hidden="true" />}</For></span>;

const drawHistory = (element: Of<"history-fold">): JSX.Element => {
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

const drawActions = (element: Of<"action-bar">, _id: string, context: Context, primaryOnly?: boolean): JSX.Element =>
  <div class="panel-actions">
    <For each={element.children}>{id => {
      const child = context.panel.elements[id];

      if (child?.kind !== "button") return draw(id, context);

      const primary = id === element.default && (!asking(child) || child.action.answer);

      if (primaryOnly === false && primary) return null;

      if (primaryOnly && !primary) return null;

      return primary ? drawDefault(child, id, context) : drawQuiet(child, id, context);
    }}</For>
  </div>;

const drawDetail = (ids: readonly string[], context: Context): JSX.Element => {
  const kind = (id: string) => context.panel.elements[id]?.kind;
  const heading = ids.find(id => kind(id) === "heading");
  const bar = ids.find(id => kind(id) === "action-bar");
  const barElement = bar === undefined ? undefined : context.panel.elements[bar];
  const rest = ids.filter(id => id !== heading && id !== bar);

  if (heading === undefined || barElement?.kind !== "action-bar") return drawAll(ids, context);

  return <>
    <div class="panel-detail-head">{draw(heading, context)}{drawActions(barElement, bar ?? "", context, false)}</div>
    {drawAll(rest, context)}
    {drawActions(barElement, bar ?? "", context, true)}
  </>;
};

const MENU_INSET = { x: 40, y: 20 } as const;

const LETTERS = "abcdefghilnopqrstuvwyz".split("");

type Drawers = { [K in Element["kind"]]: (element: Of<K>, id: string, context: Context) => JSX.Element };

const drawers: Drawers = {
  stack: drawStack, "wait-row": drawWait, row: drawRow, button: drawButton,
  heading: drawLead, sentence: drawSentence,
  text: drawText,
  select: (element, id, context) => drawSelect(element, id, sendingOf(element, id, context)),
  toggle: (element, id, context) => drawToggle(element, id, sendingOf(element, id, context)),
  "text-area": (element, id, context) => <TextArea element={element} id={id} sending={sendingOf(element, id, context)} />,
  progress: drawProgress,
  chip: element => <span class="panel-chip" data-tone={element.tone}>{element.text}</span>,
  "step-track": drawStepTrack, statechart: (element, id, context) => drawStatechart(`${context.dir}/${id}`, element, context.open), "decision-head": drawDecision, "fact-row": drawFact, "choice-row": drawChoice, "error-excerpt": drawError, "action-bar": drawActions, "history-fold": drawHistory,
  "value-chip": (element, _id, context) => element.copy === true
    ? <Tip kind="changing" text={copy.copyBranch}>{trigger => <button {...trigger()} type="button" class="panel-branch" data-button="quiet" data-tone={shadeTone(element.tone)} onClick={() => context.copy(element.text)}>{element.text}</button>}</Tip>
    : <span class="panel-chip" data-tone={shadeTone(element.tone)}>{element.text}</span>,
  details: (element, _id, context) => <Disclosure class="panel-fold panel-details" label={element.summary}>{drawAll(element.children, context)}</Disclosure>,
  input: (element, id, context) => <PanelInput element={element} id={id} context={context} />, columns: drawColumns, card: drawCard, sheet: nothing,
  path: (element, id, context) => drawPath(element, id, { key: `${context.dir}/${id}`, press: pressStep(element, context), children: ids => drawAll(ids, context), openFile: context.openFile }),
  split: (element, id, context) => drawSplit(element, id, context), facts: drawFacts, fold: (element, id, context) => drawFoldOf(element, id, context, (label, children) => <Listbox class="panel-waits" label={label} disabled={context.down} value={context.chosen} onValueChange={context.choose}>{children()}</Listbox>),
  header: drawHeader, segments: drawSegments, list: drawList, "list-row": nothing, "key-hints": element => <KeyHints element={element} />,
};

const drawn = (element: Element, id: string, context: Context): JSX.Element => {
  // SAFETY: `drawers[kind]` takes exactly the Element of that kind.
  const drawer = drawers[element.kind] as (element: Element, id: string, context: Context) => JSX.Element;

  return drawer(element, id, context);
};

const defaultOf = (panel: Panel, chosen: string | undefined): string | undefined => {
  const wait = chosen === undefined ? undefined : panel.elements[chosen];

  if (wait?.kind !== "wait-row") return undefined;

  for (const id of wait.children) {
    const child = panel.elements[id];

    if (child?.kind !== "action-bar") continue;

    const button = panel.elements[child.default];

    return button?.kind === "button" && !asking(button) ? child.default : undefined;
  }

  return undefined;
};

const ExtensionPanel = (props: { id: string; name: string; down: boolean; health: string | null | undefined; trouble: string | undefined; cause: { state: "refused" | "restarting"; line: string | undefined } | undefined }) => {
  const { panels, app, rail, project } = useConnectedProject();
  const dir = () => dirOf(props.id);
  const [focused, setFocused] = createSignal(false);
  const [sent, setSent] = createSignal<string>();
  const menu = panelMenu();
  const [items, setItems] = createSignal<readonly MenuItem[]>([]);
  let section: HTMLElement | undefined;

  void panels.read(untrack(dir));

  const drawing = createMemo(() => {
    const current = panels.current(dir());

    return current?.panel && current.render ? { panel: current.panel, render: current.render } : undefined;
  }, { equals: (a, b) => a?.render === b?.render });

  const hasFocus = () => section?.contains(document.activeElement) ?? false;

  const [drafts, setDrafts] = createSignal<Readonly<Record<string, string>>>({});

  createEffect(() => ({ render: drawing()?.render, kept: untrack(hasFocus), before: untrack(() => snapshot(section)), sent: untrack(sent) }), ({ kept, before, sent: after }) => {
    if (after !== undefined) setDrafts({});

    restore(section, before, kept);
  });

  const spent = () => sent() === drawing()?.render;

  const queue = createQueuedPress(() => drawing()?.render, () => panels.current(dir()), spent, id => withLiveButton(drawing(), id, (element, now) => press(element, id, contextOf(now))));

  const click = async (render: string, element: string, inputs: Record<string, string> = {}): Promise<void> => {
    if (props.down || sent() === render) return;

    setSent(render);
    await app.rpc("panel.click", { render, element, inputs }).catch(queue.drop);
    queue.answer();
  };

  const menuOf = (id: string): readonly MenuItem[] => {
    const element = drawing()?.panel.elements[id];

    return (element?.kind === "wait-row" || element?.kind === "card" || element?.kind === "list-row" ? element.menu : undefined) ?? [];
  };

  const showMenu = (id: string, anchor: HTMLElement | { x: number; y: number }): boolean => {
    const list = menuOf(id);

    if (props.down || list.length === 0) return false;

    setItems(list);
    void menu.open({ anchor });

    return true;
  };

  const sheet = createSheet(drawing, (render, id, inputs) => { void click(render, id, inputs); });

  const contextOf = ({ panel, render }: { panel: Panel; render: string }): Context => ({ copy: text => { void writeText(app, text); }, panel, render, dir: dir(), get down() { return props.down; }, get focused() { return focused(); }, get spent() { return spent(); }, get chosen() { return panels.chosen(dir()); }, choose: id => panels.choose(dir(), id), forget: () => panels.forget(dir()), click: (element, inputs) => click(render, element, inputs), openFile: path => { void app.openInEditor(path); }, edited: queue.edited, pending: queue.pending, later: queue.later, draft: id => drafts()[id], type: (id, value) => setDrafts(now => ({ ...now, [id]: value })), sheet: sheet.open, ask: item => panels.askOn(props.name, item), answer: (todo, choice) => { void app.rpc("todo.answer", { id: todo, choice }); }, open });

  const choose = (itemId: string) => {
    const now = drawing();
    const item = now ? find(items(), itemId) : undefined;

    if (now && item) act(item.action, item.id, contextOf(now));
  };

  const typing = (event: Event) => event.target instanceof Element && event.target.closest("input, textarea") !== null;

  const menued = () => {
    const id = panels.chosen(dir());

    return id !== undefined && menuOf(id).length > 0;
  };

  const chosenItem = () => {
    const id = panels.chosen(dir());
    const element = id === undefined ? undefined : drawing()?.panel.elements[id];

    return element?.kind === "card" || element?.kind === "list-row" ? { id: id ?? "", element } : undefined;
  };

  const walk = itemWalk({ section: () => section, chosen: () => chosenItem()?.id, move: by => panels.move(dir(), by), choose: id => panels.choose(dir(), id) });

  const onItem = (event: Event) => {
    if (props.down || typing(event) || !chosenItem()) return false;

    const control = event.target instanceof Element ? event.target.closest("button, [role=button], [role=radio], [role=checkbox]") : null;

    return control === null || control.closest(".panel-card, .panel-row-face") !== null;
  };

  const letter = (key: string) => {
    const now = drawing();
    const item = chosenItem();

    return now && keyed(key, item ? menuOf(item.id) : [], contextOf(now));
  };

  const [peeking, setPeeking] = createSignal(false);
  const peeked = () => (peeking() ? peekOf(chosenItem()?.element) : undefined);

  registerKeys({ kind: "region", element: () => section }, [{
    chords: LETTERS,
    when: event => !props.down && !typing(event) && letter(event.key.toUpperCase()) !== undefined,
    run: event => letter(event.key.toUpperCase())?.(),
  }, {
    chords: ["x"],
    when: event => onItem(event) || chosenItem()?.element.kind === "list-row",
    run: () => { tickWith(chosenItem()?.id, drawing(), contextOf); },
  }, {
    chords: ["Space"],
    when: event => onItem(event) && Boolean(chosenItem()?.element.peek),
    run: () => setPeeking(open => !open),
  }, {
    chords: ["Escape"],
    when: () => peeking(),
    run: () => setPeeking(false),
  }, {
    chords: ["Enter"],
    when: event => onItem(event) && letter("Enter") !== undefined,
    run: () => letter("Enter")?.(),
  }, {
    chords: ["ArrowLeft", "ArrowRight"],
    when: event => onItem(event),
    run: event => walk.across(event.key === "ArrowRight" ? 1 : -1),
  }, {
    chords: ["j", "k"],
    when: event => onItem(event),
    run: event => walk.along(event.key === "j" ? 1 : -1),
  }, {
    chords: ["ArrowUp", "ArrowDown"],
    when: event => !props.down && !typing(event),
    run: event => {
      if (event.target instanceof Element && event.target.closest("[role=listbox]")) return;

      event.preventDefault(); walk.along(event.key === "ArrowDown" ? 1 : -1); },
  }, {
    chords: ["Enter"],
    when: event => !props.down && focused() && !typing(event) && !(event.target instanceof Element && event.target.closest("button, [role=button], [role=listbox]")),
    run: event => {
      const now = drawing();
      const element = now ? defaultOf(now.panel, panels.chosen(dir())) : undefined;
      const button = element === undefined ? undefined : now?.panel.elements[element];

      if (!now || element === undefined || button?.kind !== "button") return;

      event.preventDefault();

      if (button.action.open) {
        open(button.action.open.agent);

        return;
      }

      void click(now.render, element);
    },
  }, {
    chords: ["m"],
    when: event => !props.down && !typing(event) && menued(),
    run: event => {
      const id = panels.chosen(dir());
      const target = id === undefined ? null : section?.querySelector<HTMLElement>(`[data-menu="${CSS.escape(id)}"]`);

      const at = chosenItem() && target?.getBoundingClientRect();

      if (id !== undefined && target && showMenu(id, at ? { x: at.left + MENU_INSET.x, y: at.top + MENU_INSET.y } : target)) event.preventDefault();
    },
  }]);

  const paneOf = (): Pane => {
    const at = section?.getBoundingClientRect();

    return at ? { left: at.left, right: window.innerWidth - at.right, top: at.top } : { left: 0, right: 0, top: 0 };
  };

  const open = (agent: string) => rail.select(agent, "open");

  return <>
  <section class="extension-panel" ref={element => { section = element; }} tabindex="0" aria-label={copy.panel(extensionLabel(props.name))} data-down={props.down ? "" : undefined} data-focused={focused() ? "" : undefined}
    onContextMenu={event => {
      const id = event.target instanceof Element ? event.target.closest("[data-menu]")?.getAttribute("data-menu") : null;

      if (id && (panels.choose(dir(), id), showMenu(id, { x: event.clientX, y: event.clientY }))) event.preventDefault();
    }}
    onFocusIn={() => setFocused(true)} onFocusOut={event => { if (!(event.relatedTarget instanceof Node) || !event.currentTarget.contains(event.relatedTarget)) setFocused(false); }}>
    <Show when={props.down && drawing()}><p class="panel-health">{props.health}</p></Show>
    <Show when={!props.down && props.trouble && (drawing() || !props.cause)}><p class="panel-health" dir="auto">{props.trouble}</p></Show>
    <Show when={drawing()} keyed fallback={<Show when={props.cause} fallback={<Show when={props.down} fallback={<Show when={!props.trouble && panels.current(dir()) !== undefined}><p class="panel-empty">{copy.beforeShow}</p></Show>}><div class="panel-split" data-columns=""><div class="panel-list"><EmptyState art="sitting-reading" {...{ title: copy.off(extensionLabel(props.name), project.name) }} line={copy.turnItOn} action={<BusyButton kind="primary" busyLabel={copy.sending} onClick={() => app.rpc("extension.setOn", { dir: dir(), on: true })}>{copy.turnOn(extensionLabel(props.name))}</BusyButton>} /></div><div class="panel-detail" /></div></Show>}>{cause => <div class="panel-split" data-columns=""><div class="panel-list"><EmptyState art="sitting-reading" {...{ title: cause().state === "refused" ? copy.didNotStart(extensionLabel(props.name)) : copy.restarting(extensionLabel(props.name)), line: cause().line ?? "" }} /></div><div class="panel-detail" /></div>}</Show>}>
      {({ panel, render }) => draw(panel.root, contextOf({ panel, render }))}
    </Show>
    <PanelMenu controller={menu} items={items()} onChoose={choose} restore={() => section} />
    <Show when={sheet.sheet()}>{shown => <PanelSheet pane={paneOf()} sheet={shown()} state={sheet} busy={spent()} />}</Show>
  </section>
  <Show when={peeked()}>{item => <PeekCard name={item().name} peek={item().peek} />}</Show>
  </>;
};

const tellSelected = async (app: AppSeam, name: string, selected: boolean) => {
  const rows = await app.rpc("action.list", null);

  if (rows.some(row => row.name === `${name}.selected`)) await app.rpc("action.run", { name: `${name}.selected`, args: [{ key: "selected", value: String(selected) }] });
};

export const ExtensionCentre = () => {
  const { rail, app } = useConnectedProject();

  const selected = createMemo(() => {
    const node = rail.nodes.find(each => each.id === rail.selected());

    return node?.kind === "extension" ? node : undefined;
  });

  const [failure, setFailure] = createSignal<string | null>(null);
  const [untold, setUntold] = createSignal<{ name: string; line: string }>();
  let told: { name: string; panel: boolean } | undefined;
  const waiting: { name: string; selected: boolean }[] = [];
  let draining = false;

  const drain = async () => {
    if (draining) return;

    draining = true;

    for (let next = waiting.shift(); next !== undefined; next = waiting.shift()) {
      try {
        await tellSelected(app, next.name, next.selected);
      } catch (error) {
        const line = copy.selectFailed(extensionLabel(next.name), plainFailure(error instanceof Error ? error : new Error(String(error))));

        setFailure(line);

        if (next.selected) setUntold({ name: next.name, line });
      }
    }

    draining = false;
  };

  const tell = (name: string, selected: boolean) => {
    waiting.push({ name, selected });
    void drain();
  };

  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => setFailure(null) });

  const chosen = () => {
    const node = selected();

    return node && { name: node.name, running: node.state === "running", down: isDown(node.state), panel: node.panel };
  };

  createEffect(chosen, node => {
    const before = told;
    const restarted = before !== undefined && before.panel && node?.panel === false;

    told = node?.running && !node.down ? { name: node.name, panel: node.panel } : undefined;

    if (before !== undefined && (before.name !== node?.name || node.down)) {
      setFailure(null);
      tell(before.name, false);
    }

    if (told !== undefined && (before?.name !== told.name || restarted)) {
      setFailure(null);
      setUntold(undefined);
      tell(told.name, true);
    }
  });

  const [last, setLast] = createSignal<{ state: "refused" | "restarting"; line: string | undefined }>();

  createEffect(() => {
    const node = selected();

    return node && { state: node.state, line: node.supervision ?? undefined };
  }, now => {
    if (now?.state === "refused" || now?.state === "restarting") setLast({ state: now.state, line: now.line });
    else if (now?.state !== "starting") setLast(undefined);
  });

  const cause = () => {
    const node = selected();

    return node?.panel === false && node.state !== "running" && node.state !== "stopped" ? last() : undefined;
  };

  const trouble = (node: Extract<RailNode, { kind: "extension" }>): string | undefined => {
    if (node.state !== "running") return node.supervision ?? node.state;

    const missed = untold();

    return !node.panel && missed?.name === node.name ? missed.line : undefined;
  };

  return <Show when={selected()}>{node => <>
    <ExtensionPanel id={node().id} name={node().name} down={isDown(node().state)} health={node().state === "refused" ? node().supervision ?? node().health : node().health} trouble={trouble(node())} cause={cause()} />
  </>}</Show>;
};
