import { Collapsible } from "./Collapsible";
import { Icon } from "../ink/Icon";
import "./Disclosure.css";
import type { JSX } from "@solidjs/web";

export const Disclosure = (props: { class?: string; label: string; defaultOpen?: boolean; children: JSX.Element }): JSX.Element => (
  <Collapsible.Root class={props.class} defaultOpen={props.defaultOpen ?? false}>
    <Collapsible.Trigger data-button="quiet" class="word disclosure-trigger"><Icon name="right" />{props.label}</Collapsible.Trigger>
    <Collapsible.Content>{props.children}</Collapsible.Content>
  </Collapsible.Root>
);
