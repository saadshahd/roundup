import { isDoor } from "../state/doorNode";
import { createMemo, createSignal, flush, For, Show, untrack } from "solid-js";
import { Dynamic } from "@solidjs/web";
import { findTargets } from "../terminal/links";
import { focusPane } from "../bubbles/focus";
import { TargetText } from "../terminal/TargetText";
import type { AskPart } from "@contracts/ask/AskPart";
import type { Target } from "@contracts/ask/Target";
import { copy } from "./copy";
import { createCut } from "../ink/Tip";
import { DialogFailure } from "../ink/MountedLine";
import { KindGlyph, LABELS } from "../ink/KindGlyph";
import { FailureLine, shownKind } from "../ink/FailureLine";
import { useConnectedProject } from "../state/connectedProject";
import type { AskEntry } from "../state/asks";
import { registerKeys, type KeyScope } from "../keys/registry";
import { Tip, type OwnTriggerProps, type Trigger } from "../ui/Tip";
import { Select } from "../ui/Select";
import { IconButton } from "../ui/IconButton";
import { Icon } from "../ink/Icon";

const workstreamOf = (part: AskPart): string | null =>
  part.placement.kind === "routed" ? part.placement.workstream : part.placement.kind === "new" ? (part.placement.workstream ?? null) : null;

const STATE_WORDS: Record<AskPart["state"], string> = {
  placing: copy.askPlacing,
  waiting: copy.askWaiting,
  queued: copy.askQueued,
  typed: copy.askSent,
  failed: copy.askFailed,
  dropped: copy.askDropped,
};

const isUnresolved = (asks: ReturnType<typeof useConnectedProject>["asks"], entry: AskEntry, index: number, part: AskPart) =>
  part.state !== "dropped" && !asks.acknowledged(entry, index);

export const openPart = (connected: ReturnType<typeof useConnectedProject>, entry: AskEntry, index: number, id: string, onOpened: () => void): void => {
  const dest = connected.asks.destination(entry, index);

  if (dest && !dest.local) {
    dest.open(id);
    onOpened();

    return;
  }

  connected.rail.select(id);
  onOpened();
  flush();
  focusPane();
};

export const AskRows = (props: { onOpened: () => void; onStopped: (text: string) => void; keys: KeyScope }) => {
  const connected = useConnectedProject();
  const { asks, rail } = connected;

  const parts = createMemo(() => {
    const shown = new Set<string>();

    return asks.entries().flatMap(entry => entry.parts.map((part, index) => {
      const id = workstreamOf(part);
      const live = part.state === "typed" && id !== null && !shown.has(id);

      if (live) shown.add(id!);

      return { entry, part, index, live };
    }));
  });

  const where = (entry: AskEntry, index: number, part: AskPart): string => {
    const placement = part.placement;
    const dest = asks.destination(entry, index);
    const nodes = dest && !dest.local ? dest.nodes() : rail.nodes;
    const nameOf = (id: string): string => nodes.find((node) => node.id === id)?.name ?? id;

    const name = placement.kind === "routed" ? nameOf(placement.workstream)
      : placement.kind === "new" ? (placement.workstream === undefined ? placement.title : nameOf(placement.workstream))
      : placement.kind === "extension" ? nameOf(placement.extension)
      : placement.question;

    return dest && placement.kind !== "unclear" && placement.kind !== "extension" ? copy.askWhere(dest.project.name, name) : name;
  };

  const live = () => parts().filter(row => isUnresolved(asks, row.entry, row.index, row.part));

  const rows = (items: ReturnType<typeof parts>) => <ul class="ask-rows" aria-label={copy.askRows}>
    <For each={items}>{({ entry, part, index, live }) => <AskRow live={live} keys={props.keys} entry={entry} part={part} index={index} where={where(entry, index, part)} workstream={workstreamOf(part)} stopped={props.onStopped} onOpened={props.onOpened} />}</For>
  </ul>;

  return <Show when={live().length > 0}><div class="ask-content">
    <Show when={live().length > 0}><section class="ask-parts" aria-label={copy.askRows}>

      {rows(live())}
    </section></Show>
  </div></Show>;
};

const AskRow = (props: { live: boolean; keys: KeyScope; entry: AskEntry; part: AskPart; index: number; where: string; workstream: string | null; stopped: (text: string) => void; onOpened: () => void }) => {
  const connected = useConnectedProject();
  const { asks, rail, project } = connected;

  let button: HTMLButtonElement | undefined;
  const [isLinkFocused, setIsLinkFocused] = createSignal(false);
  const [text, isTextCut] = createCut(() => props.part.text);
  const [name, isNameCut] = createCut(() => props.where);
  const tooltip = () => [isTextCut() ? props.part.text : null, isNameCut() ? props.where : null].filter(Boolean).join("\n");

  const arrows = [{
    chords: ["ArrowUp", "ArrowDown"],
    when: (event: KeyboardEvent) => event.target === button,
    run: (event: KeyboardEvent) => {
      const lines = [...(button?.closest(".ask-content")?.querySelectorAll<HTMLButtonElement>('button.ask-line, button.ask-open') ?? [])];
      const index = lines.findIndex((row) => row === button);
      lines[index + (event.key === "ArrowDown" ? 1 : -1)]?.focus();
    },
  }];

  registerKeys({ kind: "region", element: () => button }, arrows);
  registerKeys(untrack(() => props.keys), arrows);

  const dest = () => asks.destination(props.entry, props.index);
  const foreign = () => dest()?.local === false ? dest() : null;

  const node = () => (props.workstream === null ? undefined : (foreign()?.nodes() ?? rail.nodes).find((each) => each.id === props.workstream));

  const open = (): void => {
    const target = node();

    if (!target) return;

    openPart(connected, props.entry, props.index, target.id, props.onOpened);
  };

  const status = () => (props.live && props.part.state === "typed" ? doorNode()?.status ?? null : null);

  const doorNode = () => {
    const found = node();

    return found && isDoor(found) ? found : undefined;
  };

  const dismissed = () => node() !== undefined && foreign() === null && rail.dismissed(node()!);
  const asking = () => !props.entry.pending && (props.part.state === "waiting" || props.part.state === "failed");
  const busy = () => asks.picking(props.entry.key, props.index);
  const failure = () => asks.partFailure(props.entry.key, props.index);

  const pick = (target: Target): void => void asks.pick(props.entry.key, props.index, target);

  const candidates = () => (props.part.placement.kind === "unclear" ? props.part.placement.candidates : []);
  const others = () => rail.nodes.filter((each) => each.kind === "workstream" && !candidates().includes(each.id));

  const stop = (): void => void asks.pick(props.entry.key, props.index, { kind: "drop" }).then(failure => { if (failure === null) props.stopped(props.entry.text); });

  const linked = () => findTargets(props.part.text, true).length > 0;

  const line = (trigger: Trigger) => {
    const own: OwnTriggerProps = {
      ref: text,
      onFocusIn: (event: FocusEvent) => {
        if (event.target instanceof HTMLAnchorElement) {
          setIsLinkFocused(true);
          event.target.scrollIntoView({ block: "nearest", inline: "nearest" });
        }
      },
      onFocusOut: (event: FocusEvent & { currentTarget: HTMLElement }) => {
        setIsLinkFocused(false);

        if (!(event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget))) event.currentTarget.scrollLeft = 0;
      },
    };

    return (
    <>
      <span {...(isTextCut() ? trigger(own) : own)} class="ask-text"><TargetText objectLinks text={props.part.text} base={doorNode()?.worktree?.path ?? project.path} /></span>
      <span class="ask-where">
        <Show when={status()}>{(live) => <Tip kind="changing" text={live().kind === "error" ? live().label : LABELS[live().kind]}>{(trigger) => <span {...trigger()} class="ask-kind"><KindGlyph kind={shownKind(live(), dismissed())} /></span>}</Tip>}</Show>
        <Tip kind="changing" text={props.where} disabled={!isNameCut()}>{(trigger) => <span {...trigger({ ref: name })} class="ask-name">{props.where}</span>}</Tip>
      </span>
      <span class="ask-state" data-state={props.part.state}>{STATE_WORDS[props.part.state]}<Show when={props.part.state === "queued"}>
        <span class="ask-cause">{copy.askQueuedCause(props.where)}</span>
      </Show><Show when={props.part.state === "placing" || props.part.state === "queued"}>
        <IconButton aria-label={props.part.state === "queued" ? copy.askStopQueued : copy.askStopPlacing} aria-disabled={props.entry.pending ? "true" : undefined} class="ask-stop" onClick={stop}><Icon name="x" /></IconButton>
      </Show></span>
    </>
    );
  };

  return (
    <li data-overview-item={props.entry.key + ":" + props.index} class="ask-row" data-state={props.part.state}>
      <Tip kind="changing" class="ask-tip" text={tooltip()} disabled={!tooltip() || isLinkFocused()}>{(trigger, focus) => (
        <Dynamic component={node() && !linked() ? "button" : "div"} {...focus} onClick={open}
          ref={(element: HTMLElement) => { if (element instanceof HTMLButtonElement) button = element; }} class={`ask-line ${node() ? "row-wash" : ""}`} data-linked={linked() ? "true" : undefined} data-feedback="ink">
          <Show when={node() && linked()}><button type="button" class="ask-open" data-feedback="ink" aria-label={`${props.part.text} ${props.where} ${STATE_WORDS[props.part.state]}`} ref={element => { button = element; }} /></Show>
          {line(trigger)}
        </Dynamic>
      )}</Tip>
      <Show when={!dismissed()}><FailureLine status={status()} dismiss={() => { const each = node();

 if (each) rail.dismiss(each); }} /></Show>
      <Show when={asking()}>
        <div class="ask-back">
          <p class="ask-reason">{props.part.reason ?? (props.part.placement.kind === "unclear" ? props.part.placement.question : "")}</p>
          <div class="ask-choices">
            <For each={candidates()}>
              {(id) => <button type="button" data-button="quiet" disabled={busy()} onClick={() => pick({ kind: "workstream", id })}>{rail.nodes.find((each) => each.id === id)?.name ?? id}</button>}
            </For>
            <Show when={others().length > 0}>
              <Select label={copy.askAnotherWorkstream} value="" choices={[{ value: "", label: copy.askAnotherWorkstream }, ...others().map((each) => ({ value: each.id, label: each.name }))]}
                onValueChange={(id) => { if (id !== "" && !busy()) pick({ kind: "workstream", id }); }} />
            </Show>
            <button type="button" data-button="quiet" disabled={busy()} onClick={() => pick({ kind: "new" })}>{copy.askNewWorkstream}</button>
            <button type="button" data-button="quiet" disabled={busy()} onClick={() => pick({ kind: "drop" })}>{copy.askDrop}</button>
          </div>
          <DialogFailure message={failure()?.message} dismiss={() => { const each = failure();

 if (each) asks.dismiss(each); }} />
        </div>
      </Show>
    </li>
  );
};
