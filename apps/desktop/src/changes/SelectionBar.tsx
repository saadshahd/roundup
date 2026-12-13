import { createSignal, Show } from "solid-js";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { Popover } from "../ui/Popover";
import { anchorBox } from "../ui/anchorBox";
import { copy } from "./copy";

const [owner, setOwner] = createSignal<object>();

export const createBarOwner = () => {
  const token = {};

  return { shown: () => owner() === token, show: () => setOwner(token), hide: () => { if (owner() === token) setOwner(undefined); } };
};

const lastSelected = (host: HTMLElement | undefined) => [...host?.querySelector("diffs-container")?.shadowRoot?.querySelectorAll<HTMLElement>("[data-selected-line]") ?? []].at(-1);

const reach = (host: HTMLElement | undefined) => {
  const pane = host?.getBoundingClientRect() ?? new DOMRect();
  const row = anchorBox(lastSelected(host)) ?? pane;

  return new DOMRect(pane.right, row.top, 0, row.height);
};

export const SelectionBar = (props: { open: boolean; host: HTMLElement | undefined; note: () => void; dismiss: () => void }) => (
  <Show when={props.open}>
    <Popover.Root open closeOnInteractOutside onOpenChange={({ open }) => { if (!open) props.dismiss(); }}>
      <Popover.Content side="left" align="center" class="selection-bar" aria-label={copy.selectionBar}
        anchor={{ getBoundingClientRect: () => reach(props.host) }}>
        <IconButton aria-label={copy.noteOn.lines} onClick={props.note}><Icon name="note-plus" /></IconButton>
      </Popover.Content>
    </Popover.Root>
  </Show>
);
