import { Toggle, ToggleGroup } from "@ui-sdk/solid/toggle";
import { For } from "solid-js";
import type { JSX } from "@solidjs/web";

export type ToggleChoice = { value: string; label: string; class?: string; radio?: boolean; checked?: boolean; content: JSX.Element };

export const ToggleChoices = (props: {
  class?: string;
  label: string;
  choices: readonly ToggleChoice[];
  value: string | null;
  onValueChange: (value: string | null) => void;
  onKeyDown?: (event: KeyboardEvent) => void;
}): JSX.Element => (
  <ToggleGroup class={props.class} aria-label={props.label} value={props.value === null ? [] : [props.value]} onValueChange={(value) => props.onValueChange(value[0] ?? null)} onKeyDown={props.onKeyDown}>
    <For each={props.choices}>{(choice) => (
      <Toggle value={choice.value} aria-label={choice.label} class={choice.class} role={choice.radio ? "radio" : undefined} ref={(node: HTMLElement) => { if (choice.radio) queueMicrotask(() => { node.removeAttribute("aria-pressed"); }); }} aria-checked={choice.radio ? (choice.checked ? "true" : "false") : undefined}>{choice.content}</Toggle>
    )}</For>
  </ToggleGroup>
);
