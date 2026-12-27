import { Listbox as UiListbox, ListboxItem as UiListboxItem } from "@ui-sdk/solid/listbox";
import type { JSX } from "@solidjs/web";

export const Listbox = (props: {
  class?: string;
  label: string;
  disabled?: boolean;
  value: string | undefined;
  onValueChange: (value: string) => void;
  onPick?: () => void;
  children: JSX.Element;
}): JSX.Element =>
  <UiListbox class={props.class} aria-label={props.label} disabled={props.disabled ?? false} value={props.value ?? null} onValueChange={value => { if (value !== null) props.onValueChange(value); }} onClick={event => { if (event.target instanceof Element && event.target.closest("[role=option]")) props.onPick?.(); }}>
    {props.children}
  </UiListbox>;

export const ListboxItem = (props: { class?: string; value: string; children: JSX.Element; "data-tracked"?: string | undefined; "data-tone"?: string | undefined; "data-gap"?: string | undefined; "data-menu"?: string | undefined; "data-said"?: string | undefined; "data-mark"?: string | undefined }): JSX.Element =>
  <UiListboxItem class={props.class} value={props.value} data-tracked={props["data-tracked"]} data-tone={props["data-tone"]} data-gap={props["data-gap"]} data-menu={props["data-menu"]} data-said={props["data-said"]} data-mark={props["data-mark"]}>{props.children}</UiListboxItem>;
