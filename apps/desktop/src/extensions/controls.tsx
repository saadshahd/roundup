import { createSignal, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { Element } from "@contracts/extension/Element";
import type { PathLink } from "@contracts/extension_board/PathLink";
import { Checkbox } from "../ui/Checkbox";
import { Field } from "../ui/Field";
import { Progress } from "../ui/Progress";
import { Select } from "../ui/Select";
import { copy } from "./copy";

type Of<K extends Element["kind"]> = Extract<Element, { kind: K }>;

export const TEXT_AREA_MAX = 8000;

export type Sending = { off: boolean; send: (inputs: Record<string, string>) => void; draft: (id: string) => string | undefined; type: (id: string, value: string) => void };

export const Linked = (props: { link: PathLink | null | undefined; class?: string }): JSX.Element =>
  <Show when={props.link}>{link => <a class={props.class ?? "panel-link-out"} href={link().url}>{link().text}</a>}</Show>;

export const drawText = (element: Of<"text">): JSX.Element =>
  <p class="panel-text" data-quiet={element.quiet ? "" : undefined} data-error={element.error ? "" : undefined}>{element.text}<Show when={element.link}>{" "}<Linked link={element.link} /></Show></p>;

export const drawSelect = (element: Of<"select">, id: string, sending: Sending): JSX.Element =>
  <div class="panel-control" data-field={id}>
    <Select label={element.label} choices={element.options.map(option => ({ value: option.id, label: option.label }))} value={element.value ?? ""} disabled={sending.off}
      onValueChange={value => { if (value !== element.value) sending.send({ [element.name]: value }); }} />
  </div>;

export const drawToggle = (element: Of<"toggle">, id: string, sending: Sending): JSX.Element =>
  <Checkbox class="panel-control panel-toggle" checked={element.on} disabled={sending.off} controlRef={box => { box.dataset["field"] = id; }}
    onCheckedChange={checked => { if (checked !== element.on) sending.send({ [element.name]: String(checked) }); }}>{element.label}</Checkbox>;

export const TextArea = (props: { element: Of<"text-area">; id: string; sending: Sending }): JSX.Element => {
  const [focused, setFocused] = createSignal(false);
  const text = () => props.sending.draft(props.id) ?? props.element.value ?? "";
  const over = () => [...text()].length > TEXT_AREA_MAX;

  return <Field.Root class="panel-control panel-text-area" invalid={over()}>
    <Field.Label>{props.element.label}</Field.Label>
    <Field.Textarea class="panel-field" rows={6} data-field={props.id} disabled={props.sending.off && !focused()} value={text()}
      onValueChange={value => props.sending.type(props.id, value)}
      onFocus={() => setFocused(true)}
      onBlur={() => {
        setFocused(false);

        if (over() || props.sending.draft(props.id) === undefined) return;
        props.sending.send({ [props.element.name]: text() });
      }} />
    <Show when={over()}><Field.ErrorText class="panel-field-error">{copy.tooLong(TEXT_AREA_MAX)}</Field.ErrorText></Show>
  </Field.Root>;
};

export const drawProgress = (element: Of<"progress">): JSX.Element =>
  <div class="panel-control panel-progress"><Progress label={element.label} value={element.done} max={Math.max(element.total, 1)} /></div>;
