import { Show } from "solid-js";
import type { ComponentProps, JSX } from "@solidjs/web";
import { TreeItem, TreeItemIndicator } from "@ui-sdk/solid/tree";
import { tabStop } from "../ui/TreeView";
import { Icon } from "./Icon";

export const SectionHead = (props: {
  icon: ComponentProps<typeof Icon>["name"];
  label: string;
  count?: number | undefined;
  action?: JSX.Element;
  disclosure?: { value: string; open: boolean; setOpen(open: boolean): void };
}) => (
  <Show when={props.disclosure} fallback={<div class="section-head"><Icon name={props.icon} /><span>{props.label}</span></div>}>
    {(disclosure) => <div class="section-head-row"><TreeItem value={disclosure().value} aria-label={props.label} class="section-head" data-count={props.count !== undefined ? "" : undefined} data-button="quiet" render={tabStop(() => true)} onClick={event => {
      if (!event.defaultPrevented) disclosure().setOpen(!disclosure().open);
    }} onKeyDown={event => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        disclosure().setOpen(!disclosure().open);

        return;
      }

      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      event.preventDefault();
      disclosure().setOpen(event.key === "ArrowRight");
    }}>
      <Icon name={props.icon} /><span>{props.label}</span>
      <Show when={props.count !== undefined}><span class="section-count" aria-hidden="true">{props.count}</span></Show>
      <TreeItemIndicator><Icon name="right" /></TreeItemIndicator>
    </TreeItem>{props.action}</div>}
  </Show>
);
