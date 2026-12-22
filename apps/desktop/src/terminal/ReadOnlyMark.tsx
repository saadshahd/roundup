import { Show } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { Icon } from "../ink/Icon";
import { Tip } from "../ui/Tip";
import { copy } from "./copy";

export const readOnlyIn = (nodes: readonly RailNode[], terminal: string): boolean => nodes.some(node => node.kind === "agent" && node.terminal_id === terminal && node.place !== undefined);

export const ReadOnlyMark = (props: { selected: RailNode | null; terminal: string | null }) => (
  <Show when={props.terminal !== null && props.selected?.kind === "agent" && props.selected.place !== undefined}>
    <Tip kind="changing" text={copy.readOnlyTip}>{trigger => <span {...trigger()} class="pane-read-only" role="img" aria-label={copy.readOnlyTip}><Icon name="lock" /></span>}</Tip>
  </Show>
);
