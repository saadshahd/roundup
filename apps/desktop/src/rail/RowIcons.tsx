import { copy } from "./copy";
import { Show } from "solid-js";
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

export const RowIcons = (props: { actions: RowActions; clearAction?: JSX.Element; wait?: JSX.Element; children?: JSX.Element }) => {
  const own = () => props.actions.kind === "group" ? undefined : props.actions;
  const agent = () => props.actions.kind === "agent" ? props.actions : undefined;

  return <span class="row-icons" role="group" aria-label={copy.rowActions}>
    <Slot name="restart">{props.clearAction}<Show when={own()?.restart}>{restart => <RowIcon name="rotate-cw" label={copy.restart} disabled={restart().pending} onClick={() => restart().run()} />}</Show></Slot>
    <Slot name="run">
      {props.children}
      <Show when={own()?.stop}>{stop => <RowIcon name="pause" label={copy.stop} onClick={stop()} tooltip={agent()?.ci ? copy.stopCancelsRun : undefined} />}</Show>
      <Show when={agent()?.play}>{play => <RowIcon name="play" label={copy.resume} onClick={play()} />}</Show>
    </Slot>
    <Show when={props.wait}><Slot name="wait">{props.wait}</Slot></Show>
    <Slot name="more"><RowIcon name="more" label={copy.rowActions} onClick={click => props.actions.menu(click)} /></Slot>
  </span>;
};
