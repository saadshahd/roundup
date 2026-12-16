import { createSignal, For, Show, untrack } from "solid-js";
import type { ConnectedProject } from "../state/connectedProject";
import { anchorBox } from "../ui/anchorBox";
import { Popover } from "../ui/Popover";
import { Field } from "../ui/Field";
import { failureOf } from "../app/failureOf";
import { queueFocus } from "../keys/focus";
import { copy } from "./copy";
import { localInput, snoozable, snoozePresets, typedUntil } from "./snooze";
import "./snooze.css";

type Target = { id: string; anchor: HTMLElement };

/** NSZ1: the picker of one Agent's snooze: three presets and a typed time. */
export const SnoozePicker = (props: { target: Target | null; choose: (id: string, until: number) => void; close: () => void; now?: () => number }) =>
  <Show when={props.target} keyed>{target => {
    const now = () => props.now?.() ?? Date.now();
    const [typed, setTyped] = createSignal(localInput(now() + 3_600_000));
    const until = () => typedUntil(typed(), now());

    const close = () => {
      props.close();
      queueFocus(() => target.anchor.focus({ preventScroll: true }));
    };

    const pick = (at: number) => {
      close();
      queueMicrotask(() => props.choose(target.id, at));
    };

    const confirm = () => {
      const at = until();

      if (at !== null) pick(at);
    };

    return <Popover.Root open closeOnInteractOutside finalFocusEl={() => target.anchor} onOpenChange={({ open }) => { if (!open) close(); }}>
      <Popover.Content side="bottom" align="start" anchor={{ getBoundingClientRect: () => untrack(() => anchorBox(target.anchor) ?? target.anchor.getBoundingClientRect()) }} class="snooze-picker" aria-label={copy.snooze}>
        <For each={snoozePresets(now())}>{preset => <button type="button" data-button="quiet" class="word" onClick={() => pick(preset.until)}>{preset.label}</button>}</For>
        <Field.Root invalid={until() === null}>
          <Field.Label>{copy.snoozeUntil}</Field.Label>
          <Field.Input type="datetime-local" value={typed()} onValueChange={setTyped} />
        </Field.Root>
        <button type="button" data-button="primary" class="word" disabled={until() === null} onClick={confirm}>{copy.snooze}</button>
      </Popover.Content>
    </Popover.Root>;
  }}</Show>;

/** NSZ1, NSZ2d: the open picker and the two calls; a refused call reports its message through `onFailure`. */
export const createSnooze = ({ app, rail, daemonExit }: Pick<ConnectedProject, "app" | "rail" | "daemonExit">, onFailure: (message: string, id: string) => void, rowElement: (id: string) => HTMLElement | undefined) => {
  const [target, setTarget] = createSignal<Target | null>(null);

  const available = (id: string | undefined) => daemonExit() === null && rail.nodes.some(node => node.id === id && snoozable(node));

  const call = async <Result,>(id: string, run: () => Promise<Result>) => {
    const message = await failureOf(run);

    if (message !== null) onFailure(message, id);
  };

  return {
    target,
    available,
    open: (id: string, anchor?: HTMLElement | undefined) => {
      const element = anchor ?? rowElement(id);

      if (element && available(id)) { element.focus(); setTarget({ id, anchor: element }); }
    },
    close: () => setTarget(null),
    snooze: (id: string, until: number) => call(id, () => app.rpc("agent.snooze", { id, until })),
    unsnooze: (id: string) => call(id, () => app.rpc("agent.unsnooze", { id })),
  };
};
