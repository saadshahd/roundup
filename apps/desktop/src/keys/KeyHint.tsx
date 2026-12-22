import type { KeyText } from "./chords";
import "./styles.css";
import { Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { KeyChip } from "./KeyChip";

export const KeyHint = (props: { keys: KeyText; children: JSX.Element; chipAfter?: boolean; bare?: boolean; class?: string; labelClass?: string }) => {
  const label = () => <span class={`key-hint-label ${props.labelClass ?? ""}`}>{props.children}</span>;

  return (
    <span class={`${props.bare ? "" : "hint"} key-hint ${props.class ?? ""}`}>
      <Show when={props.chipAfter} fallback={<><KeyChip keys={props.keys} />{" "}{label()}</>}>{label()}{" "}<KeyChip keys={props.keys} /></Show>
    </span>
  );
};
