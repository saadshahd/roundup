import { copy } from "./copy";
import { children, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { ownKeys, type RowActions } from "./rows";

const RowIcon = (props: { name: "rotate-cw" | "pause" | "play" | "more"; label: string; tooltip?: string | undefined; disabled?: boolean; onClick: (click: MouseEvent) => void }) => (
  <IconButton
    icon={props.name === "more" ? "more" : undefined}
    aria-label={props.label}
    {...(props.tooltip ? { tooltip: props.tooltip } : {})}
    aria-disabled={props.disabled ? "true" : undefined}
    {...ownKeys}
    onClick={(click) => {
      click.stopPropagation();
      props.onClick(click);
    }}
  >
    <Icon name={props.name} />
  </IconButton>
);

const Slot = (props: { name: "restart" | "run" | "wait" | "more"; children?: JSX.Element }) => <span class="action-slot" data-slot={props.name}>{props.children}</span>;

export const RowIcons = (props: { actions: RowActions; wait?: JSX.Element; children?: JSX.Element }) => {
  const own = () => props.actions.kind === "workstream" || props.actions.kind === "agent" ? props.actions : undefined;

  const door = children(() => props.children);
  const any = () => !!(own()?.restart || door.toArray().length > 0 || !!props.wait || (props.actions.kind === "agent" && (props.actions.stop || props.actions.play)));

  return <span class="row-icons" data-actions={any() ? "" : undefined} role="group" aria-label={copy.rowActions}>
    <Slot name="restart"><Show when={own()?.restart}>{restart => <RowIcon name="rotate-cw" label={copy.restart} disabled={restart().pending} onClick={() => restart().run()} />}</Show></Slot>
    <Slot name="run">
      {door()}
      <Show when={props.actions.kind === "agent" ? props.actions.stop : undefined}>{(stop) => <RowIcon name="pause" label={copy.stop} onClick={stop()} tooltip={props.actions.kind === "agent" && props.actions.ci ? copy.stopCancelsRun : undefined} />}</Show>
      <Show when={props.actions.kind === "agent" ? props.actions.play : undefined}>{(play) => <RowIcon name="play" label={props.actions.kind === "agent" && props.actions.restart ? copy.resume : copy.restart} onClick={play()} />}</Show>
    </Slot>
    <Show when={props.wait}><Slot name="wait">{props.wait}</Slot></Show>
    <Slot name="more"><Show when={own()?.restart}>{restart => <RowIcon name="more" label={copy.rowActions} onClick={restart().menu} />}</Show></Slot>
  </span>;
};
