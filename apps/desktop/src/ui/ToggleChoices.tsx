import { Toggle, ToggleGroup } from "@ui-sdk/solid/toggle";
import { For } from "solid-js";
import type { JSX } from "@solidjs/web";

export type ToggleChoice = { value: string; label: string; class?: string; radio?: boolean; checked?: boolean; content: JSX.Element };

const dropPressed = (node: HTMLElement) => {
  const drop = () => node.removeAttribute("aria-pressed");
  drop();
  new MutationObserver(drop).observe(node, { attributes: true, attributeFilter: ["aria-pressed"] });
};

const holdRole = (node: HTMLElement) => {
  const set = () => { if (node.getAttribute("role") !== "radiogroup") node.setAttribute("role", "radiogroup"); };

  set();
  new MutationObserver(set).observe(node, { attributes: true, attributeFilter: ["role"] });
};

export const ToggleChoices = (props: {
  class?: string;
  label: string;
  choices: readonly ToggleChoice[];
  value: string | null;
  onValueChange: (value: string | null) => void;
  onKeyDown?: (event: KeyboardEvent) => void;
}): JSX.Element => (
  <ToggleGroup class={props.class} ref={(node: HTMLElement) => { if (props.choices.some((choice) => choice.radio)) holdRole(node); }} aria-label={props.label} value={props.value === null ? [] : [props.value]} onValueChange={(value) => props.onValueChange(value[0] ?? null)} onKeyDown={props.onKeyDown}>
    <For each={props.choices}>{(choice) => (
      <Toggle value={choice.value} ref={(node: HTMLElement) => { if (choice.radio) dropPressed(node); }} aria-label={choice.label} class={choice.class} role={choice.radio ? "radio" : undefined} aria-checked={choice.radio ? (choice.checked ? "true" : "false") : undefined}>{choice.content}</Toggle>
    )}</For>
  </ToggleGroup>
);
