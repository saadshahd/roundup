import "./Field.css";
import "./Switch.css";
import { Switch as UiSwitch, SwitchThumb } from "@ui-sdk/solid/switch";
import { createUniqueId, Show } from "solid-js";
import type { JSX } from "@solidjs/web";

export const Switch = (props: { class?: string; checked: boolean; disabled?: boolean; invalid?: boolean; description?: string; showDescription?: boolean; onCheckedChange: (checked: boolean) => void; children: JSX.Element }): JSX.Element => {
  const descriptionId = createUniqueId(), labelId = createUniqueId();

  return (
    <label class={`app-switch ${props.class ?? ""}`} data-disabled={props.disabled ? "" : undefined} data-invalid={props.invalid ? "" : undefined}>
      <UiSwitch class="app-switch-track" checked={props.checked} disabled={props.disabled ?? false} data-invalid={props.invalid ? "" : undefined} aria-invalid={props.invalid ? "true" : undefined} aria-labelledby={labelId} aria-describedby={props.description ? descriptionId : undefined}
        onCheckedChange={checked => props.onCheckedChange(checked)}>
        <SwitchThumb class="app-switch-thumb" />
      </UiSwitch>
      <span id={labelId} class="app-switch-label">{props.children}</span>
      <Show when={props.description}><span id={descriptionId} class="app-switch-description" aria-hidden={props.showDescription ? "true" : undefined} hidden={!props.showDescription}>{props.description}</span></Show>
    </label>
  );
};
