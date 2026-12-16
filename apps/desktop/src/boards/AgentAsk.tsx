import { createSignal, Show } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { Field } from "../ui/Field";
import { Combobox } from "../ui/Combobox";
import { Popover } from "../ui/Popover";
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
  const [picking, setPicking] = createSignal(false);
  const [query, setQuery] = createSignal("");
  const [highlight, setHighlight] = createSignal<string | null>(null);
  const [chosen, setChosen] = createSignal<string | null>(null);

  const agent = () => {
    const id = chosen() ?? props.preferred;

    return props.agents.find(node => node.id === id) ?? props.agents[0];
  };

  let trigger: HTMLButtonElement | undefined;

  const shown = () => props.agents.filter(node => node.name.toLowerCase().includes(query().trim().toLowerCase())).map(node => ({ value: node.id, label: node.name }));

  const closePicker = () => {
    setPicking(false);
    setQuery("");
    setHighlight(null);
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
      <button type="button" class="board-action" data-button="quiet" disabled={!props.enabled || props.agents.length === 0} aria-expanded={open() ? "true" : "false"} onClick={() => setOpen(!open())}>{props.label}</button>
      <Show when={props.showReason && props.agents.length === 0}><span class="board-reason">{copy.noAgent}</span></Show>
      <Show when={open() && props.enabled && agent()}>
        <form class="board-ask-form" onSubmit={send}>
          <Show when={props.agents.length > 1}>
            <Popover.Root closeOnInteractOutside={false} open={picking()} onOpenChange={({ open }) => { if (!open) closePicker(); }}>
              <Popover.Trigger render={attributes => <button {...attributes} type="button" class="board-action" data-button="quiet" aria-label={copy.agentLabel} ref={element => { trigger = element; }} onClick={() => setPicking(!picking())}>{agent()?.name}</button>} />
              <Popover.Content side="bottom" align="start">
                <Combobox.Root items={shown()} inputValue={query()} onInput={setQuery} highlightedValue={highlight() ?? shown()[0]?.value ?? null} onHighlightChange={setHighlight}
                  onSelect={value => { setChosen(value); closePicker(); }} label={copy.agentLabel} placeholder={copy.agentLabel} empty={copy.noMatch} row={item => <span>{item.label}</span>} />
              </Popover.Content>
            </Popover.Root>
          </Show>
          <Field.Root>
            <Field.Input aria-label={props.field} value={text()} onInput={event => setText(event.currentTarget.value)} />
          </Field.Root>
          <button type="submit" class="board-action" data-button="primary">{copy.send}</button>
        </form>
      </Show>
    </div>
  );
};
