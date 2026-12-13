import { Listbox as UiListbox, ListboxItem as UiListboxItem } from "@ui-sdk/solid/listbox";
import type { JSX } from "@solidjs/web";

export const Listbox = (props: {
  class?: string;
  label: string;
  disabled?: boolean;
  value: string | undefined;
  onValueChange: (value: string) => void;
  children: JSX.Element;
}): JSX.Element =>
  <UiListbox class={props.class} aria-label={props.label} disabled={props.disabled ?? false} value={props.value ?? null} onValueChange={value => { if (value !== null) props.onValueChange(value); }}>
    {props.children}
  </UiListbox>;

export const ListboxItem = (props: { class?: string; value: string; children: JSX.Element }): JSX.Element =>
  <UiListboxItem class={props.class} value={props.value}>{props.children}</UiListboxItem>;
