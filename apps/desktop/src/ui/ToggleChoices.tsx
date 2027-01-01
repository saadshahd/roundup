import { Radio, RadioGroup } from "@ui-sdk/solid/radio";
import { For } from "solid-js";
import type { JSX } from "@solidjs/web";

export type ToggleChoice = { value: string; label: string; class?: string; content: JSX.Element };

export const ToggleChoices = (props: {
  class?: string;
  label: string;
  choices: readonly ToggleChoice[];
  value: string | null;
  disabled?: boolean;
  onValueChange: (value: string | null) => void;
}): JSX.Element => (
  <RadioGroup class={props.class} aria-label={props.label} disabled={props.disabled ?? false} value={props.value} onValueChange={(value) => props.onValueChange(value)}>
    <For each={props.choices}>{(choice) => (
      <Radio value={choice.value} aria-label={choice.label} class={choice.class} onKeyDown={(event: KeyboardEvent) => { if (event.key === "Enter") { event.preventDefault(); props.onValueChange(choice.value); } }}>{choice.content}</Radio>
    )}</For>
  </RadioGroup>
);
