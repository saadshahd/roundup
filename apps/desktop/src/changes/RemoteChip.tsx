import { Icon } from "../ink/Icon";
import { StateMark } from "../ink/StateMark";
import { IconButton } from "../ui/IconButton";
import { Show } from "solid-js";
import { copy } from "./copy";
import { causeOf, wordsOf, type RemoteChip as Chip } from "./remote";

export const RemoteChip = (props: { chip: Chip; fetch: () => void; retry: () => void }) => (
  <span class="changes-remote">
    <StateMark text={[props.chip.kind === "fetching" ? copy.fetching : wordsOf(props.chip), causeOf(props.chip)].filter(Boolean).join(": ")} busy={props.chip.kind === "fetching"} />
    <Show when={props.chip.kind === "moved"}><IconButton aria-label={copy.fetch} onClick={() => props.fetch()}><Icon name="arrow-down" /></IconButton></Show>
    <Show when={props.chip.kind === "failed"}><IconButton aria-label={copy.retry} onClick={() => props.retry()}><Icon name="rotate-cw" /></IconButton></Show>
  </span>
);
