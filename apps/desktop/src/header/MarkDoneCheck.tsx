import { Show } from "solid-js";
import { IconButton } from "../ui/IconButton";
import { Icon } from "../ink/Icon";
import { markDoneOf } from "../rail/attention";
import type { RailState } from "../state/rail";
import { copy } from "./copy";

/** U7915g: the window bar's Mark done, for the selected row: the Rail's own dismissal, in a slot that is always laid out. */
export const MarkDoneCheck = (props: { rail: RailState | undefined }) => {
  const mark = () => {
    const node = props.rail?.nodes.find(each => each.id === props.rail?.selected());

    return props.rail && node ? markDoneOf(props.rail, node) : undefined;
  };

  const lit = () => mark()?.offered() === true;

  return <span class="mark-done-slot"><Show when={props.rail}>
    <IconButton aria-label={copy.markDone} aria-disabled={lit() ? undefined : "true"} data-lit={lit() ? "" : undefined} onClick={() => mark()?.run()}><Icon name="check" /></IconButton>
  </Show></span>;
};
