import { createSignal, For, Show } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { Field } from "../ui/Field";
import { copy } from "./copy";

type Props = {
  label: string;
  field: string;
  agents: readonly RailNode[];
  preferred: string | null;
  enabled: boolean;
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
      <button type="button" class="board-action" disabled={!props.enabled || props.agents.length === 0} aria-expanded={open() ? "true" : "false"} onClick={() => setOpen(!open())}>{props.label}</button>
      <Show when={props.agents.length === 0}><span class="board-reason">{copy.noAgent}</span></Show>
      <Show when={open() && props.enabled && agent()}>
        <form class="board-ask-form" onSubmit={send}>
          <Show when={props.agents.length > 1}>
            <select aria-label={copy.agentLabel} value={agent()?.id} onChange={event => setChosen(event.currentTarget.value)}>
              <For each={props.agents}>{node => <option value={node.id}>{node.name}</option>}</For>
            </select>
          </Show>
          <Field.Root>
            <Field.Input aria-label={props.field} value={text()} onInput={event => setText(event.currentTarget.value)} />
          </Field.Root>
          <button type="submit" class="board-action">{copy.send}</button>
        </form>
      </Show>
    </div>
  );
};
