import { createSignal } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { Field } from "../ui/Field";
import { Combobox } from "../ui/Combobox";
import { copy } from "./copy";

type Props = {
  field: string;
  agents: readonly RailNode[];
  preferred: string | null;
  own: string | null;
  onSend(agent: RailNode | null, text: string): void;
};

const NEW = "board-agent:new";

export const AgentAsk = (props: Props) => {
  const [text, setText] = createSignal("");
  const [chosen, setChosen] = createSignal<string | null>(null);

  const own = () => props.agents.find(node => node.id === props.own);

  const rows = () => [
    { value: own()?.id ?? NEW, label: own()?.name ?? copy.newBoardAgent },
    ...props.agents.filter(node => node !== own()).map(node => ({ value: node.id, label: node.name })),
  ];

  const picked = () => {
    const [first] = rows();
    const value = chosen() ?? props.preferred ?? first?.value;

    return rows().find(row => row.value === value)?.value ?? first?.value ?? NEW;
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || text() === "") return;

    event.preventDefault();
    setText("");
  };

  const send = (event: SubmitEvent) => {
    event.preventDefault();

    const value = text().trim();

    if (value === "") return;

    props.onSend(props.agents.find(node => node.id === picked()) ?? null, value);
    setText("");
  };

  return (
    <form class="board-ask-form" onSubmit={send} onKeyDown={onKeyDown}>
      <Combobox.Picker label={copy.agentLabel} value={picked()} items={rows()} onSelect={setChosen} />
      <Field.Root>
        <Field.Input aria-label={props.field} placeholder={props.field} value={text()} onInput={event => setText(event.currentTarget.value)} />
      </Field.Root>
      <button type="submit" class="board-action" data-button="primary">{copy.send}</button>
    </form>
  );
};
