import { createSignal, Show } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { Field } from "../ui/Field";
import { Combobox } from "../ui/Combobox";
import { copy } from "./copy";

type Props = {
  label: string;
  field: string;
  agents: readonly RailNode[];
  preferred: string | null;
  enabled: boolean;
  showReason: boolean;
  onSend(agent: RailNode, text: string): void;
};

export const AgentAsk = (props: Props) => {
  const [open, setOpen] = createSignal(false);
  const [text, setText] = createSignal("");
  const [chosen, setChosen] = createSignal<string | null>(null);

  const agent = () => {
    const id = chosen() ?? props.preferred;

    return props.agents.find(node => node.id === id) ?? props.agents[0];
  };

  let trigger: HTMLButtonElement | undefined;
  let form: HTMLFormElement | undefined;

  const toggle = () => {
    const next = !open();

    setOpen(next);

    if (next) queueMicrotask(() => form?.querySelector("input")?.focus());
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;

    event.preventDefault();
    setOpen(false);
    trigger?.focus();
  };

  const send = (event: SubmitEvent) => {
    event.preventDefault();

    const target = agent();
    const value = text().trim();

    if (!target || value === "") return;

    props.onSend(target, value);
    setText("");
    setOpen(false);
  };

  return (
    <div class="board-ask">
      <button ref={trigger} type="button" class="board-action" data-button="quiet" disabled={!props.enabled || props.agents.length === 0} aria-expanded={open() ? "true" : "false"} onClick={toggle}>{props.label}</button>
      <Show when={props.showReason && props.agents.length === 0}><span class="board-reason">{copy.noAgent}</span></Show>
      <Show when={open() && props.enabled && agent()}>
        <form ref={form} class="board-ask-form" onSubmit={send} onKeyDown={onKeyDown}>
          <Show when={props.agents.length > 1}>
            <Combobox.Picker quiet label={copy.agentLabel} value={agent()?.id ?? ""} items={props.agents.map(node => ({ value: node.id, label: node.name }))} onSelect={setChosen} />
          </Show>
          <Field.Root>
            <Field.Input aria-label={props.field} placeholder={props.field} value={text()} onInput={event => setText(event.currentTarget.value)} />
          </Field.Root>
          <button type="submit" class="board-action" data-button="primary">{copy.send}</button>
        </form>
      </Show>
    </div>
  );
};
