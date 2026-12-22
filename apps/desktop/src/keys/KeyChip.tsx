import type { KeyText } from "./chords";
import "./styles.css";
import { For } from "solid-js";

export const KeyChip = (props: { keys: KeyText }) => (
  <span class="key-chips"><For each={props.keys.split(/\s+/u).filter((press) => press !== "" && press !== "/")}>{(press, index) =>
    <>{index() > 0 ? " " : ""}<kbd class="key-chip"><For each={press.match(/[⌃⌥⇧⌘]|[^⌃⌥⇧⌘]+/gu) ?? []}>{key => <span>{key}</span>}</For></kbd></>
  }</For></span>
);
