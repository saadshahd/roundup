import type { JSX } from "@solidjs/web";
import { Show } from "solid-js";
import { Tip } from "../ui/Tip";
import "./StateMark.css";

export const StateMark = (props: { text: string | null | false | undefined; class?: string; live?: "off" | "polite"; busy?: boolean; press?: number }): JSX.Element => (
  <Tip kind="changing" content={props.text || undefined} disabled={!props.text}>
    {trigger => <span {...trigger()} class={`state-mark${props.class ? ` ${props.class}` : ""}`} role="status" aria-live={props.live} aria-atomic="true" aria-label={props.text || undefined} aria-busy={props.busy ? "true" : undefined} data-state={props.text ? "on" : undefined}>
      <Show when={String(props.press ?? 0)} keyed>{_press => <span class="state-mark-text">{props.text || ""}</span>}</Show>
    </span>}
  </Tip>
);
