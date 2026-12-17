import { createSignal, Show } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { Field } from "../ui/Field";
import { Combobox } from "../ui/Combobox";
import { copy } from "./copy";

type Props = {
  field: string;
  agents: readonly RailNode[];
  preferred: string | null;
  onSend(agent: RailNode, text: string): void;
};

export const AgentAsk = (props: Props) => {
  const [text, setText] = createSignal("");
  const [chosen, setChosen] = createSignal<string | null>(null);

  const agent = () => {
    const id = chosen() ?? props.preferred;

    return props.agents.find(node => node.id === id) ?? props.agents[0];
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || text() === "") return;

    event.preventDefault();
    setText("");
  };

  const send = (event: SubmitEvent) => {
    event.preventDefault();

    const target = agent();
    const value = text().trim();

    if (!target || value === "") return;

    props.onSend(target, value);
    setText("");
  };

  return (
    <Show when={agent()} fallback={<span class="board-reason">{copy.noAgent}</span>}>
      {current => (
        <form class="board-ask-form" onSubmit={send} onKeyDown={onKeyDown}>
          <Combobox.Picker label={copy.agentLabel} value={current().id} items={props.agents.map(node => ({ value: node.id, label: node.name }))} onSelect={setChosen} />
          <Field.Root>
            <Field.Input aria-label={props.field} placeholder={props.field} value={text()} onInput={event => setText(event.currentTarget.value)} />
          </Field.Root>
          <button type="submit" class="board-action" data-button="primary">{copy.send}</button>
        </form>
      )}
    </Show>
  );
};
