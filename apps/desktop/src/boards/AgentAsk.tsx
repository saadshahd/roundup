import { createSignal, Show } from "solid-js";
import { Field } from "../ui/Field";
import { Combobox } from "../ui/Combobox";
import { copy } from "./copy";

type Props = {
  field: string;
  options: readonly { value: string; label: string }[];
  preferred: string | null;
  onSend(value: string, text: string): void;
};

/** The Board composer. The field holds its own text: a controlled value let the field's restore write back a stale "" over each keystroke. */
export const AgentAsk = (props: Props) => {
  const [chosen, setChosen] = createSignal<string | null>(null);
  let field: HTMLInputElement | undefined;

  const agent = () => {
    const id = chosen() ?? props.preferred;

    return props.options.find(option => option.value === id) ?? props.options[0];
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !field || field.value === "") return;

    event.preventDefault();
    field.value = "";
  };

  const send = (event: SubmitEvent) => {
    event.preventDefault();

    const target = agent();
    const value = field?.value.trim() ?? "";

    if (!target || !field || value === "") return;

    props.onSend(target.value, value);
    field.value = "";
  };

  return (
    <Show when={agent()}>
      {current => (
        <form class="board-ask-form" onSubmit={send} onKeyDown={onKeyDown}>
          <Combobox.Picker label={copy.agentLabel} value={current().value} items={props.options} onSelect={setChosen} />
          <Field.Root>
            <Field.Input ref={element => { field = element; }} aria-label={props.field} placeholder={props.field} />
          </Field.Root>
          <button type="submit" class="board-action" data-button="primary">{copy.send}</button>
        </form>
      )}
    </Show>
  );
};
